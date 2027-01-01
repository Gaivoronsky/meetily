//! Inference with the ONNX files: the encoder once for a piece of sound, then the decoder token by token.
//!
//! The prompt is `prompt_template` in `processor_config.json` of the
//! [models](https://huggingface.co/onnx-community/cohere-transcribe-2.0-nano-ONNX). The parts are put together as by
//! `CohereAsrV2Processor` in
//! [transformers](https://github.com/huggingface/transformers/blob/main/src/transformers/models/cohere_asr_v2/processing_cohere_asr_v2.py)
//! (Apache 2.0).

use super::features::{Features, SAMPLE_RATE};
use super::language::has_no_spaces;
use crate::audio::common::split_segment_at_silence;
use crate::audio::vad::SpeechSegment;
use crate::effort;
use anyhow::{anyhow, Context, Result};
use ort::execution_providers::CPUExecutionProvider;
use ort::memory::Allocator;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::run_options::{OutputSelector, RunOptions};
use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The model takes 35 seconds at most. `split_segment_at_silence` can go 4 seconds further to a quiet place.
const LONGEST_PIECE: usize = 30 * SAMPLE_RATE;
/// Shorter sound has no word in it
const SHORTEST_PIECE: usize = SAMPLE_RATE / 10;
/// `max_length` of `generation_config.json`, with the prompt
const MOST_TOKENS: usize = 512;
const PROMPT_TOKENS: usize = 6;
/// Nobody says so many in a second
const TOKENS_PER_SECOND: usize = 15;

/// How closely the text follows the speech
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transcript {
    /// With "um" and repeated words, as it was said
    Verbatim,
    /// Without them
    Clean,
}

impl Transcript {
    fn token(self) -> &'static str {
        match self {
            Self::Verbatim => "<|verbatim|>",
            Self::Clean => "<|clean|>",
        }
    }
}

/// One entry of the cache of the decoder
struct CacheSlot {
    input: String,
    output: String,
    /// Before the first token
    shape: [usize; 4],
}

pub struct CohereModel {
    encoder: Session,
    decoder: Session,
    cache: Vec<CacheSlot>,
    tokens: Tokens,
    features: Features,
}

impl CohereModel {
    pub fn load(dir: &Path) -> Result<Self> {
        crate::ensure_onnx_runtime_available()?;
        let decoder = session(&dir.join("onnx/decoder_model_merged_q4.onnx"))?;
        Ok(Self {
            encoder: session(&dir.join("onnx/encoder_model_q4.onnx"))?,
            cache: empty_cache(&decoder)?,
            decoder,
            tokens: Tokens::parse(&std::fs::read(dir.join("tokenizer.json"))?)?,
            features: Features::new(),
        })
    }

    /// `language`: a code of `LANGUAGES`, or `AUTOMATIC`
    pub fn transcribe(&mut self, samples: Vec<f32>, language: &str, transcript: Transcript) -> Result<String> {
        let prompt = self.tokens.prompt(language, transcript)?;
        let mut texts = Vec::new();
        for piece in pieces(samples) {
            let sound = self.encode(&piece)?;
            let tokens = self.decode(&sound, &prompt, most_tokens(piece.len()))?;
            texts.push(self.tokens.text(&tokens));
        }
        texts.retain(|text| !text.is_empty());
        Ok(texts.join(if has_no_spaces(language, &texts.concat()) { "" } else { " " }))
    }

    fn encode(&mut self, samples: &[f32]) -> Result<DynValue> {
        let features = Tensor::from_array(self.features.of(samples)?)?;
        // The others are for the times of words. Without them it takes a sixth less time.
        let only_sound = RunOptions::new()?.with_outputs(OutputSelector::no_default().with("last_hidden_state"));
        let mut outputs = self.encoder.run_with_options(ort::inputs!["input_features" => features], &only_sound)?;
        outputs.remove("last_hidden_state").context("The encoder has no output")
    }

    /// The tokens with the highest probability, up to the end of the text
    fn decode(&mut self, sound: &DynValue, prompt: &[i64], most: usize) -> Result<Vec<usize>> {
        let empty = |slot: &CacheSlot| Ok(Tensor::<f32>::new(&Allocator::default(), slot.shape)?.into_dyn());
        let mut cache = self.cache.iter().map(empty).collect::<Result<Vec<DynValue>>>()?;
        let mut next = prompt.to_vec();
        let mut written = Vec::new();
        while written.len() < most {
            let ids = Tensor::from_array(([1, next.len()], next))?;
            let mut inputs: Vec<(Cow<str>, SessionInputValue)> = vec![("input_ids".into(), ids.into()), ("encoder_hidden_states".into(), sound.into())];
            inputs.extend(self.cache.iter().zip(cache).map(|(slot, value)| (slot.input.as_str().into(), value.into())));
            let mut outputs = self.decoder.run(inputs)?;

            let token = most_likely(&outputs["logits"])?;
            if token == self.tokens.end {
                return Ok(without_loop(written));
            }
            written.push(token);
            next = vec![token as i64];
            cache = self.cache.iter().map(|slot| outputs.remove(&slot.output).with_context(|| format!("The decoder has no {}", slot.output))).collect::<Result<_>>()?;
        }
        log::warn!("Cohere Transcribe has not ended the text of a piece after {} tokens", most);
        Ok(without_loop(written))
    }
}

/// Longer sound is cut at quiet places.
fn pieces(samples: Vec<f32>) -> Vec<Vec<f32>> {
    let end_timestamp_ms = samples.len() as f64 * 1000.0 / SAMPLE_RATE as f64;
    let whole = SpeechSegment { samples, start_timestamp_ms: 0.0, end_timestamp_ms, confidence: 1.0 };
    let pieces = split_segment_at_silence(&whole, LONGEST_PIECE).into_iter().map(|piece| piece.samples);
    pieces.filter(|piece| piece.len() >= SHORTEST_PIECE).collect()
}

fn most_tokens(samples: usize) -> usize {
    (PROMPT_TOKENS + samples * TOKENS_PER_SECOND / SAMPLE_RATE).min(MOST_TOKENS - PROMPT_TOKENS)
}

/// A text that goes round in a circle until its end gets these words only once. This is not looked for while the model
/// writes: somebody can say a sentence five times and then another one, which must not be lost.
fn without_loop(mut tokens: Vec<usize>) -> Vec<usize> {
    if let Some(length) = before_loop(&tokens) {
        log::warn!("Cohere Transcribe repeats itself at the end of a piece");
        tokens.truncate(length);
    }
    tokens
}

/// If the end goes round in a circle: the length of the text with these words once. Somebody can say "no" ten times, but
/// not 24 times.
fn before_loop(tokens: &[usize]) -> Option<usize> {
    const LONGEST_ROUND: usize = 40;
    const FEWEST_ROUNDS: usize = 4;
    const FEWEST_TOKENS: usize = 24;
    (1..=LONGEST_ROUND).find_map(|round| {
        let looped = round * FEWEST_ROUNDS.max(FEWEST_TOKENS.div_ceil(round));
        let start = tokens.len().checked_sub(looped)?;
        let is_same = |at: &usize| tokens[*at] == tokens[at + round];
        if !(start..tokens.len() - round).all(|at| is_same(&at)) {
            return None;
        }
        let first = (0..start).rev().take_while(is_same).last().unwrap_or(start);
        Some(first + round)
    })
}

/// The next token after the last one of the input
fn most_likely(logits: &DynValue) -> Result<usize> {
    let (shape, logits) = logits.try_extract_tensor::<f32>()?;
    let vocabulary = *shape.last().context("The decoder has no output")? as usize;
    let last = &logits[logits.len() - vocabulary..];
    last.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|(token, _)| token).context("The decoder has no output")
}

/// On the CPU, as Parakeet. CoreML has no `MatMulNBits`, which most of the work here is, see the operators of its
/// [provider](https://onnxruntime.ai/docs/execution-providers/CoreML-ExecutionProvider.html).
fn session(path: &Path) -> Result<Session> {
    let build = || {
        let builder = Session::builder()?
            .with_optimization_level(GraphOptimizationLevel::Level3)?
            .with_execution_providers([CPUExecutionProvider::default().build()])?;
        effort::with_workers(builder)?.commit_from_file(path)
    };
    build().map_err(|e: ort::Error| anyhow!("{}: {}", path.file_name().unwrap_or_default().to_string_lossy(), e))
}

/// The inputs tell the size, because the models differ in the number of layers.
fn empty_cache(decoder: &Session) -> Result<Vec<CacheSlot>> {
    let slots = decoder.inputs.iter().filter_map(|input| Some((input, input.name.strip_prefix("past_key_values.")?)));
    slots
        .map(|(input, name)| {
            let shape = input.input_type.tensor_shape().filter(|shape| shape.len() == 4).with_context(|| format!("{} has no size", input.name))?;
            Ok(CacheSlot { input: input.name.clone(), output: format!("present.{name}"), shape: [1, shape[1] as usize, 0, shape[3] as usize] })
        })
        .collect()
}

/// What is needed of `tokenizer.json` to turn tokens into text
#[derive(Deserialize)]
struct TokenizerFile {
    added_tokens: Vec<AddedToken>,
    model: Vocabulary,
}

#[derive(Deserialize)]
struct AddedToken {
    id: usize,
}

#[derive(Deserialize)]
struct Vocabulary {
    vocab: HashMap<String, usize>,
}

struct Tokens {
    ids: HashMap<String, usize>,
    /// The text of each token. Those that control the model have none.
    texts: Vec<Vec<u8>>,
    end: usize,
}

impl Tokens {
    fn parse(json: &[u8]) -> Result<Self> {
        let file: TokenizerFile = serde_json::from_slice(json)?;
        let controls: HashSet<usize> = file.added_tokens.iter().map(|token| token.id).collect();
        let ids = file.model.vocab;
        let mut texts = vec![Vec::new(); ids.values().max().map_or(0, |last| last + 1)];
        for (token, id) in ids.iter().filter(|(_, id)| !controls.contains(id)) {
            texts[*id] = bytes_of(token);
        }
        let end = *ids.get("<|endoftext|>").context("The tokenizer has no token for the end")?;
        Ok(Self { ids, texts, end })
    }

    /// `prompt_template` of `processor_config.json`: a text with punctuation and capitals
    fn prompt(&self, language: &str, transcript: Transcript) -> Result<Vec<i64>> {
        let language = format!("<|{language}|>");
        let prompt: [&str; PROMPT_TOKENS] = ["▁", "<|startofcontext|>", "<|startoftranscript|>", "<|pnc|>", transcript.token(), &language];
        prompt.iter().map(|token| self.ids.get(*token).map(|id| *id as i64).with_context(|| format!("The tokenizer has no {token}"))).collect()
    }

    fn text(&self, tokens: &[usize]) -> String {
        let bytes: Vec<u8> = tokens.iter().filter_map(|token| self.texts.get(*token)).flatten().copied().collect();
        String::from_utf8_lossy(&bytes).trim().to_string()
    }
}

/// `▁` is a space, and `<0xE2>` one byte of a character without a token of its own.
fn bytes_of(token: &str) -> Vec<u8> {
    let byte = token.strip_prefix("<0x").and_then(|rest| rest.strip_suffix('>')).and_then(|hex| u8::from_str_radix(hex, 16).ok());
    byte.map_or_else(|| token.replace('▁', " ").into_bytes(), |byte| vec![byte])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens() -> Tokens {
        let vocab = [
            "<|endoftext|>", "<|startoftranscript|>", "<|pnc|>", "<|startofcontext|>", "<|unklang|>", "<|en|>", "<|verbatim|>", "<|clean|>",
            "▁", "▁Hello", ",", "▁wor", "ld", "<0xF0>", "<0x9F>", "<0x98>", "<0x80>",
        ];
        let vocab: serde_json::Map<_, _> = vocab.iter().enumerate().map(|(id, token)| (token.to_string(), id.into())).collect();
        let added: Vec<_> = (0..8).map(|id| serde_json::json!({ "id": id, "special": true })).collect();
        Tokens::parse(serde_json::json!({ "added_tokens": added, "model": { "vocab": vocab } }).to_string().as_bytes()).unwrap()
    }

    #[test]
    fn the_prompt_tells_the_language_and_the_kind_of_transcript() {
        assert_eq!(tokens().prompt("en", Transcript::Verbatim).unwrap(), [8, 3, 1, 2, 6, 5]);
        assert_eq!(tokens().prompt("unklang", Transcript::Clean).unwrap(), [8, 3, 1, 2, 7, 4]);
        assert!(tokens().prompt("ru", Transcript::Clean).unwrap_err().to_string().contains("<|ru|>"));
    }

    #[test]
    fn tokens_become_text_without_those_that_control_the_model() {
        assert_eq!(tokens().text(&[5, 9, 10, 11, 12, 0]), "Hello, world");
        assert_eq!(tokens().text(&[9, 8, 13, 14, 15, 16]), "Hello 😀");
        assert_eq!(tokens().text(&[]), "");
    }

    #[test]
    fn a_loop_at_the_end_is_cut_to_one_round_and_real_repetitions_stay() {
        assert_eq!(before_loop(&[]), None);
        // "No, no, no" and three times the same sentence
        assert_eq!(before_loop(&[[1, 2].repeat(10), vec![3]].concat()), None);
        assert_eq!(before_loop(&(0..12).collect::<Vec<_>>().repeat(3)), None);
        assert_eq!(before_loop(&[vec![1, 2, 3], vec![7; 23]].concat()), None);

        assert_eq!(before_loop(&[vec![1, 2, 3], vec![7; 24]].concat()), Some(4));
        let sentence: Vec<usize> = (0..12).collect();
        assert_eq!(before_loop(&[vec![90, 91], sentence.repeat(4)].concat()), Some(14));
        // The limit of tokens can end it in the middle of a round
        assert_eq!(without_loop([vec![90, 91], sentence.repeat(9), vec![0, 1, 2]].concat()), [vec![90, 91], sentence.clone()].concat());
        // What is said after it stays
        let goes_on = [sentence.repeat(5), vec![90, 91, 92]].concat();
        assert_eq!(without_loop(goes_on.clone()), goes_on);
    }

    #[test]
    fn the_number_of_tokens_depends_on_the_length_of_the_sound() {
        assert!(most_tokens(SHORTEST_PIECE) >= 6);
        assert_eq!(most_tokens(10 * SAMPLE_RATE), 156);
        assert_eq!(most_tokens(35 * SAMPLE_RATE), 506);
    }

    #[test]
    fn long_sound_is_cut_at_quiet_places_and_none_of_it_is_lost() {
        let speech = |seconds: usize| (0..seconds * SAMPLE_RATE).map(|n| if n % 40 < 20 { 0.3 } else { -0.3 }).collect::<Vec<f32>>();
        let sound = [speech(29), vec![0.0; SAMPLE_RATE / 2], speech(40)].concat();
        let parts = pieces(sound.clone());
        assert!(parts.iter().all(|part| part.len() <= 35 * SAMPLE_RATE), "{:?}", parts.iter().map(Vec::len).collect::<Vec<_>>());
        assert!((29 * SAMPLE_RATE..=29 * SAMPLE_RATE + SAMPLE_RATE / 2).contains(&parts[0].len()));
        assert_eq!(parts.concat(), sound);
        assert_eq!(pieces(speech(8)).len(), 1);
        assert!(pieces(vec![0.1; SHORTEST_PIECE - 1]).is_empty() && pieces(Vec::new()).is_empty());
    }
}
