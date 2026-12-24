//! Private local document indexing and BM25 retrieval (RAG) on PDF, Markdown, and text files.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::{LocallmyError, Result};

const MAX_DOCUMENT_BYTES: usize = 20 * 1024 * 1024;
const DEFAULT_CHUNK_CHARS: usize = 900;
const DEFAULT_CHUNK_OVERLAP: usize = 150;
const INDEX_FILENAME: &str = "index.json";

/// Public summary of a document stored in the local RAG index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentSummary {
    pub id: String,
    pub filename: String,
    pub kind: String,
    pub size_bytes: u64,
    pub chunk_count: usize,
    pub char_count: usize,
    pub added_at_unix: u64,
}

/// Indexed chunk belonging to a local document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocumentChunk {
    pub doc_id: String,
    pub filename: String,
    pub chunk_index: usize,
    pub text: String,
}

/// Excerpt returned by BM25 retrieval for grounding a model response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RetrievedChunk {
    pub doc_id: String,
    pub filename: String,
    pub chunk_index: usize,
    pub score: f64,
    pub excerpt: String,
}

/// On-disk JSON representation of all locally indexed documents.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DocumentStore {
    pub documents: Vec<DocumentSummary>,
    pub chunks: Vec<DocumentChunk>,
}

/// Manages local private documents and their searchable chunk index.
#[derive(Debug, Clone)]
pub struct DocumentManager {
    dir: PathBuf,
    store: DocumentStore,
}

impl DocumentManager {
    /// Opens (or initializes) a local document store under `dir`.
    pub fn new(dir: PathBuf) -> Result<Self> {
        fs::create_dir_all(&dir)?;
        let index_path = dir.join(INDEX_FILENAME);
        let store = if index_path.is_file() {
            fs::read_to_string(&index_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<DocumentStore>(&raw).ok())
                .unwrap_or_default()
        } else {
            DocumentStore::default()
        };
        Ok(Self { dir, store })
    }

    fn save(&self) -> Result<()> {
        fs::create_dir_all(&self.dir)?;
        let json = serde_json::to_string_pretty(&self.store)?;
        fs::write(self.dir.join(INDEX_FILENAME), json)?;
        Ok(())
    }

    pub fn list(&self) -> Vec<DocumentSummary> {
        self.store.documents.clone()
    }

    pub fn add_from_bytes(&mut self, filename: &str, bytes: &[u8]) -> Result<DocumentSummary> {
        let clean_name = sanitize_filename(filename);
        let (kind, extracted) = extract_text_from_bytes(&clean_name, bytes)?;
        let raw_chunks = chunk_text(&extracted, DEFAULT_CHUNK_CHARS, DEFAULT_CHUNK_OVERLAP);
        if raw_chunks.is_empty() {
            return Err(LocallmyError::Other(
                "Aucun texte exploitable n'a été trouvé dans ce document.".to_string(),
            ));
        }

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let id = format!("doc-{now}-{}", self.store.documents.len() + 1);

        let summary = DocumentSummary {
            id: id.clone(),
            filename: clean_name.clone(),
            kind,
            size_bytes: bytes.len() as u64,
            chunk_count: raw_chunks.len(),
            char_count: extracted.chars().count(),
            added_at_unix: now,
        };

        for (idx, text) in raw_chunks.into_iter().enumerate() {
            self.store.chunks.push(DocumentChunk {
                doc_id: id.clone(),
                filename: clean_name.clone(),
                chunk_index: idx,
                text,
            });
        }
        self.store.documents.push(summary.clone());
        self.save()?;
        Ok(summary)
    }

    pub fn delete(&mut self, doc_id: &str) -> Result<bool> {
        let before = self.store.documents.len();
        self.store.documents.retain(|d| d.id != doc_id);
        self.store.chunks.retain(|c| c.doc_id != doc_id);
        let removed = self.store.documents.len() < before;
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    pub fn clear(&mut self) -> Result<()> {
        self.store = DocumentStore::default();
        self.save()
    }

    pub fn retrieve(
        &self,
        query: &str,
        filter_doc_ids: Option<&[String]>,
        top_k: usize,
    ) -> Vec<RetrievedChunk> {
        retrieve_relevant_chunks(&self.store, query, filter_doc_ids, top_k)
    }
}

fn sanitize_filename(raw: &str) -> String {
    let base = Path::new(raw)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("document.txt")
        .trim();
    if base.is_empty() {
        "document.txt".to_string()
    } else {
        base.to_string()
    }
}

/// Extracts plain text from PDF, Markdown, plain text, and common source code formats.
pub fn extract_text_from_bytes(filename: &str, bytes: &[u8]) -> Result<(String, String)> {
    if bytes.is_empty() {
        return Err(LocallmyError::Other("Le fichier est vide.".to_string()));
    }
    if bytes.len() > MAX_DOCUMENT_BYTES {
        return Err(LocallmyError::Other(
            "Le document dépasse la taille maximale autorisée (20 Mo).".to_string(),
        ));
    }

    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "pdf" => {
            let doc = lopdf::Document::load_mem(bytes).map_err(|e| {
                LocallmyError::Other(format!("Impossible de lire le fichier PDF : {e}"))
            })?;
            let pages = doc.get_pages();
            let mut page_nums: Vec<u32> = pages.keys().copied().collect();
            page_nums.sort_unstable();

            let mut sections = Vec::new();
            for page_num in page_nums {
                if let Ok(text) = doc.extract_text(&[page_num]) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        sections.push(trimmed.to_string());
                    }
                }
            }
            let combined = sections.join("\n\n");
            if combined.trim().is_empty() {
                return Err(LocallmyError::Other(
                    "Ce PDF ne contient pas de texte sélectionnable (PDF scanné ou image)."
                        .to_string(),
                ));
            }
            Ok(("pdf".to_string(), combined))
        }
        "md" | "markdown" => Ok(("markdown".to_string(), decode_text(bytes))),
        "txt" | "csv" | "json" | "toml" | "yaml" | "yml" | "rs" | "py" | "js" | "ts" | "html"
        | "css" => Ok((ext, decode_text(bytes))),
        _ => Err(LocallmyError::Other(format!(
            "Format non pris en charge : .{ext}. Utilisez PDF, Markdown (.md), TXT ou un fichier de code."
        ))),
    }
}

fn decode_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

/// Splits text into overlapping UTF-8-safe chunks along paragraph/sentence/word boundaries.
pub fn chunk_text(text: &str, max_chars: usize, overlap_chars: usize) -> Vec<String> {
    let normalized = text.trim();
    if normalized.is_empty() {
        return Vec::new();
    }

    let chars: Vec<char> = normalized.chars().collect();
    let max_len = max_chars.max(120);
    let overlap = overlap_chars.min(max_len / 2);

    if chars.len() <= max_len {
        return vec![normalized.to_string()];
    }

    let mut chunks = Vec::new();
    let mut start = 0usize;

    while start < chars.len() {
        let mut end = (start + max_len).min(chars.len());
        if end < chars.len() {
            let search_floor = start + (max_len / 2);
            let mut best_split = None;
            for idx in (search_floor..end).rev() {
                if chars[idx] == '\n' && idx > search_floor && chars[idx.saturating_sub(1)] == '\n'
                {
                    best_split = Some(idx);
                    break;
                }
            }
            if best_split.is_none() {
                for idx in (search_floor..end).rev() {
                    if matches!(chars[idx], '.' | '!' | '?' | '\n') {
                        best_split = Some(idx + 1);
                        break;
                    }
                }
            }
            if best_split.is_none() {
                for idx in (search_floor..end).rev() {
                    if chars[idx].is_whitespace() {
                        best_split = Some(idx);
                        break;
                    }
                }
            }
            if let Some(split) = best_split
                && split > start
            {
                end = split;
            }
        }

        let chunk: String = chars[start..end].iter().collect();
        let trimmed = chunk.trim();
        if !trimmed.is_empty() {
            chunks.push(trimmed.to_string());
        }

        if end >= chars.len() {
            break;
        }
        start = end.saturating_sub(overlap);
    }

    chunks
}

fn fold_diacritics(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars().flat_map(char::to_lowercase) {
        match ch {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => out.push('a'),
            'ç' => out.push('c'),
            'è' | 'é' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'ì' | 'í' => out.push('i'),
            'ô' | 'ö' | 'ò' | 'ó' | 'õ' => out.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => out.push('u'),
            'ÿ' | 'ý' => out.push('y'),
            'ñ' => out.push('n'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            _ => out.push(ch),
        }
    }
    out
}

fn is_stopword(token: &str) -> bool {
    matches!(
        token,
        "le" | "la"
            | "les"
            | "un"
            | "une"
            | "des"
            | "de"
            | "du"
            | "et"
            | "ou"
            | "en"
            | "dans"
            | "sur"
            | "pour"
            | "par"
            | "avec"
            | "sans"
            | "est"
            | "sont"
            | "qui"
            | "que"
            | "quoi"
            | "ce"
            | "cette"
            | "ces"
            | "mon"
            | "ma"
            | "mes"
            | "ton"
            | "ta"
            | "tes"
            | "son"
            | "sa"
            | "ses"
            | "nous"
            | "vous"
            | "ils"
            | "elles"
            | "the"
            | "and"
            | "for"
            | "with"
            | "from"
            | "that"
            | "this"
            | "are"
            | "was"
            | "were"
            | "have"
            | "has"
            | "not"
            | "but"
            | "you"
            | "your"
            | "about"
            | "what"
            | "into"
    )
}

fn tokenize(text: &str) -> Vec<String> {
    let folded = fold_diacritics(text);
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|tok| tok.len() >= 2 && !is_stopword(tok))
        .map(ToString::to_string)
        .collect()
}

/// Retrieves the most relevant document chunks for `query` using local BM25 ranking.
///
/// If no query terms match (for example on generic prompts like "Résume ce document"),
/// returns the leading chunks of the attached documents so context is always available.
pub fn retrieve_relevant_chunks(
    store: &DocumentStore,
    query: &str,
    filter_doc_ids: Option<&[String]>,
    top_k: usize,
) -> Vec<RetrievedChunk> {
    if store.chunks.is_empty() || top_k == 0 {
        return Vec::new();
    }

    let filter_set: Option<HashSet<&str>> =
        filter_doc_ids.map(|ids| ids.iter().map(String::as_str).collect());

    let candidates: Vec<&DocumentChunk> = store
        .chunks
        .iter()
        .filter(|c| match &filter_set {
            Some(set) => set.contains(c.doc_id.as_str()),
            None => true,
        })
        .collect();

    if candidates.is_empty() {
        return Vec::new();
    }

    let query_terms: Vec<String> = {
        let mut seen = HashSet::new();
        tokenize(query)
            .into_iter()
            .filter(|t| seen.insert(t.clone()))
            .collect()
    };

    let n = candidates.len() as f64;
    let tokenized_docs: Vec<Vec<String>> = candidates.iter().map(|c| tokenize(&c.text)).collect();
    let avg_dl = (tokenized_docs.iter().map(Vec::len).sum::<usize>() as f64 / n).max(1.0);

    let mut df: HashMap<&str, usize> = HashMap::new();
    for tokens in &tokenized_docs {
        let unique: HashSet<&str> = tokens.iter().map(String::as_str).collect();
        for term in unique {
            *df.entry(term).or_insert(0) += 1;
        }
    }

    let k1 = 1.5;
    let b = 0.75;
    let mut scored: Vec<(usize, f64)> = Vec::new();

    if !query_terms.is_empty() {
        for (idx, tokens) in tokenized_docs.iter().enumerate() {
            if tokens.is_empty() {
                continue;
            }
            let dl = tokens.len() as f64;
            let mut tf_map: HashMap<&str, usize> = HashMap::new();
            for tok in tokens {
                *tf_map.entry(tok.as_str()).or_insert(0) += 1;
            }

            let mut score = 0.0;
            for term in &query_terms {
                let tf = *tf_map.get(term.as_str()).unwrap_or(&0) as f64;
                if tf == 0.0 {
                    continue;
                }
                let doc_freq = *df.get(term.as_str()).unwrap_or(&0) as f64;
                let idf = ((n - doc_freq + 0.5) / (doc_freq + 0.5) + 1.0).ln();
                let denom = tf + k1 * (1.0 - b + b * (dl / avg_dl));
                score += idf * ((tf * (k1 + 1.0)) / denom);
            }
            if score > 0.0 {
                scored.push((idx, score));
            }
        }
    }

    if scored.is_empty() {
        // Fallback for generic summary prompts ("résume ce document", "summarize").
        return candidates
            .into_iter()
            .take(top_k)
            .map(|c| RetrievedChunk {
                doc_id: c.doc_id.clone(),
                filename: c.filename.clone(),
                chunk_index: c.chunk_index,
                score: 0.1,
                excerpt: c.text.clone(),
            })
            .collect();
    }

    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    scored
        .into_iter()
        .take(top_k)
        .map(|(idx, score)| {
            let c = candidates[idx];
            RetrievedChunk {
                doc_id: c.doc_id.clone(),
                filename: c.filename.clone(),
                chunk_index: c.chunk_index,
                score: (score * 1000.0).round() / 1000.0,
                excerpt: c.text.clone(),
            }
        })
        .collect()
}

/// Formats retrieved local excerpts into a grounded system instruction.
pub fn build_rag_system_prompt(chunks: &[RetrievedChunk]) -> String {
    let mut out = String::from(
        "Tu es un assistant local privé. Appuie-toi en priorité sur les extraits de documents fournis ci-dessous pour répondre. \
         Cite le nom du fichier source entre crochets lorsque c'est pertinent. Si l'information ne figure pas dans les extraits, dis-le clairement.\n\n",
    );
    for (idx, chunk) in chunks.iter().enumerate() {
        out.push_str(&format!(
            "[Extrait {} | source: {}]\n{}\n\n",
            idx + 1,
            chunk.filename,
            chunk.excerpt
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Document, Object, Stream, dictionary};
    use tempfile::TempDir;

    fn build_synthetic_pdf(text: &str) -> Vec<u8> {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Courier",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! {
                "F1" => font_id,
            },
        });
        let content = lopdf::content::Content {
            operations: vec![
                lopdf::content::Operation::new("BT", vec![]),
                lopdf::content::Operation::new("Tf", vec!["F1".into(), 12.into()]),
                lopdf::content::Operation::new("Td", vec![50.into(), 700.into()]),
                lopdf::content::Operation::new("Tj", vec![Object::string_literal(text)]),
                lopdf::content::Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        };
        doc.objects.insert(pages_id, Object::Dictionary(pages));
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);

        let mut buf = Vec::new();
        doc.save_to(&mut buf).unwrap();
        buf
    }

    #[test]
    fn chunks_multibyte_french_text_safely() {
        let paragraph = "Évaluation locale des modèles de langage : confidentialité, rapidité et sécurité sur votre ordinateur. ";
        let long = paragraph.repeat(20);
        let chunks = chunk_text(&long, 350, 60);
        assert!(chunks.len() >= 3);
        assert!(chunks.iter().all(|c| !c.is_empty()));
    }

    #[test]
    fn ranks_diacritic_insensitive_bm25_and_falls_back_on_summary() {
        let tmp = TempDir::new().unwrap();
        let mut mgr = DocumentManager::new(tmp.path().to_path_buf()).unwrap();
        mgr.add_from_bytes(
            "notes.md",
            "La réunion de sécurité aura lieu jeudi à 14h. Le budget énergétique est validé."
                .as_bytes(),
        )
        .unwrap();
        mgr.add_from_bytes(
            "recette.txt",
            "Ingrédients : farine, beurre, sucre et pommes pour la tarte.".as_bytes(),
        )
        .unwrap();

        let hits = mgr.retrieve("reunion securite budget", None, 2);
        assert!(!hits.is_empty());
        assert_eq!(hits[0].filename, "notes.md");

        let fallback = mgr.retrieve("résume", None, 2);
        assert_eq!(fallback.len(), 2);

        let prompt = build_rag_system_prompt(&hits[..1]);
        assert!(prompt.contains("notes.md"));
        assert!(prompt.contains("sécurité"));
    }

    #[test]
    fn extracts_text_from_synthetic_pdf_and_persists_crud() {
        let pdf = build_synthetic_pdf("Hello local private RAG PDF");
        let tmp = TempDir::new().unwrap();
        let mut mgr = DocumentManager::new(tmp.path().to_path_buf()).unwrap();
        let summary = mgr.add_from_bytes("guide.pdf", &pdf).unwrap();
        assert_eq!(summary.kind, "pdf");
        assert!(summary.chunk_count >= 1);

        let reloaded = DocumentManager::new(tmp.path().to_path_buf()).unwrap();
        assert_eq!(reloaded.list().len(), 1);
        let hits = reloaded.retrieve("private RAG", None, 1);
        assert_eq!(hits[0].filename, "guide.pdf");

        assert!(mgr.delete(&summary.id).unwrap());
        assert!(mgr.list().is_empty());
    }
}
