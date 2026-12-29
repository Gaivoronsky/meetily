//! Models published by onnx-community on Hugging Face, with weights of 4 bits.
//!
//! The files are pinned to one revision and checked by size and SHA-256. They keep the paths of their repository, because
//! an ONNX file finds its weights by name.

pub struct ModelFile {
    pub path: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub struct ModelSpec {
    pub name: &'static str,
    pub title: &'static str,
    /// Address of the pinned revision
    pub source: &'static str,
    pub files: &'static [ModelFile],
}

impl ModelSpec {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    pub fn size_mb(&self) -> u32 {
        (self.bytes() as f64 / 1_000_000.0).round() as u32
    }
}

/// The small one first
pub const MODELS: &[ModelSpec] = &[
    ModelSpec {
        name: "transcribe-2-nano",
        title: "Cohere Transcribe 2 Nano",
        source: "https://huggingface.co/onnx-community/cohere-transcribe-2.0-nano-ONNX/resolve/772ddbc4c50b683b944afd58dc48e1bbc9040797",
        files: &[
            ModelFile { path: "tokenizer.json", bytes: 1_816_684, sha256: "e1d0e811976d86979b8d4320d26b52c626b45588b1d9bb39846613bdb054fee5" },
            ModelFile { path: "onnx/decoder_model_merged_q4.onnx", bytes: 231_730, sha256: "4cfefda868de8c21a6dc61f1b02866fa9a6a2a6adc665f3fa2ed7d7d4aae2a87" },
            ModelFile { path: "onnx/decoder_model_merged_q4.onnx_data", bytes: 119_590_912, sha256: "f16753ba8f7be5743b85430768d2f956aee6cf88bd16ca858e2234488a385a67" },
            ModelFile { path: "onnx/encoder_model_q4.onnx", bytes: 963_817, sha256: "785079b9d128be0c60875457f9d532d54a3877f9872a508618951c5806341030" },
            ModelFile { path: "onnx/encoder_model_q4.onnx_data", bytes: 423_022_036, sha256: "455bd3e0856f847048a851f46bdbd1ae1b4e270ba2b1f0e9268bfc94a5e4cfaa" },
        ],
    },
    ModelSpec {
        name: "transcribe-2",
        title: "Cohere Transcribe 2",
        source: "https://huggingface.co/onnx-community/cohere-transcribe-2.0-ONNX/resolve/03597dd031704c6ca168d70cfe7026176dd952b5",
        files: &[
            ModelFile { path: "tokenizer.json", bytes: 1_816_684, sha256: "e1d0e811976d86979b8d4320d26b52c626b45588b1d9bb39846613bdb054fee5" },
            ModelFile { path: "onnx/decoder_model_merged_q4.onnx", bytes: 455_346, sha256: "3feaf38843453f8d214ebfa74fe71fae1f2e34bdbc1a42a4568f53ff6599fb7d" },
            ModelFile { path: "onnx/decoder_model_merged_q4.onnx_data", bytes: 161_583_104, sha256: "02df5f34e56c9df9731cb07df306f28893d20eeb0f6a605296be9084b0792e3c" },
            ModelFile { path: "onnx/encoder_model_q4.onnx", bytes: 2_067_265, sha256: "34dbbc4dff74a1cf1e419f65494bad993953e125fa385cf9f32cf12a008773bf" },
            ModelFile { path: "onnx/encoder_model_q4.onnx_data", bytes: 1_073_694_164, sha256: "6e94aa110c11a693595ddbd338454807fb67af1b7c7d4f3113008b278bd3422f" },
            ModelFile { path: "onnx/encoder_model_q4.onnx_data_1", bytes: 1_047_756_800, sha256: "8b083a54bbb5f4acdb043a2465b09b1c3a9fa11807f6bf5d629ba82eeb06f5e7" },
        ],
    },
];

pub fn find_model(name: &str) -> Option<&'static ModelSpec> {
    MODELS.iter().find(|model| model.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_model_is_pinned_and_has_what_the_engine_loads() {
        for model in MODELS {
            let revision = model.source.rsplit('/').next().unwrap();
            assert!(revision.len() == 40 && revision.bytes().all(|b| b.is_ascii_hexdigit()), "{}", model.source);
            for file in model.files {
                assert!(file.sha256.len() == 64 && file.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "{}", file.path);
            }
            for path in ["tokenizer.json", "onnx/encoder_model_q4.onnx", "onnx/encoder_model_q4.onnx_data", "onnx/decoder_model_merged_q4.onnx", "onnx/decoder_model_merged_q4.onnx_data"] {
                assert!(model.files.iter().any(|file| file.path == path), "{} has no {path}", model.name);
            }
        }
        assert_eq!(MODELS.iter().map(ModelSpec::size_mb).collect::<Vec<_>>(), [546, 2287]);
        assert!(find_model("transcribe-2").is_some() && find_model("transcribe-1").is_none());
    }

    /// Pinned sources can disappear, which breaks every download.
    #[tokio::test]
    #[ignore = "needs network"]
    async fn published_files_are_available() {
        let client = reqwest::Client::new();
        for model in MODELS {
            for file in model.files {
                let url = format!("{}/{}", model.source, file.path);
                let response = client.get(&url).send().await.unwrap();
                assert!(response.status().is_success(), "{} {url}", response.status());
                assert_eq!(response.content_length(), Some(file.bytes), "{url}");
            }
        }
    }
}
