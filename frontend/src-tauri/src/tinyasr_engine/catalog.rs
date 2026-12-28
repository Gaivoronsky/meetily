//! TinyASR language packs published at <https://huggingface.co/TelegramMessenger/TinyASR>.
//!
//! Files are pinned to one Hugging Face revision and verified by size and SHA-256.
//! `languages` holds the codes stored in the pack itself, in the pack's own order.

use super::language::base_code;

/// Immutable source of every file in this catalog.
pub const BASE_URL: &str = "https://huggingface.co/TelegramMessenger/TinyASR/resolve/7a22af6ecb5b28aab96afb92be6b528b079a4d7d/models";

/// One downloadable file: served as `<file>.gz`, stored uncompressed as `<file>`.
#[derive(Debug, Clone, Copy)]
pub struct Artifact {
    pub file: &'static str,
    pub gz_bytes: u64,
    pub sha256: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct PackSpec {
    pub name: &'static str,
    pub title: &'static str,
    pub languages: &'static [&'static str],
    pub artifact: Artifact,
}

impl PackSpec {
    pub fn size_mb(&self) -> u32 {
        (self.artifact.gz_bytes as f64 / (1024.0 * 1024.0)).round() as u32
    }

    /// Codes offered in the UI: Meetily's ISO 639 codes, without script and dialect variants.
    pub fn ui_languages(&self) -> Vec<String> {
        let mut codes: Vec<String> = Vec::new();
        for language in self.languages {
            let code = match *language {
                "no-Nynorsk" => "nn",
                other => base_code(other),
            };
            if !codes.iter().any(|known| known == code) {
                codes.push(code.to_string());
            }
        }
        codes
    }
}

/// Voice activity detector shared by all packs.
pub const VAD: Artifact = Artifact { file: "silero_vad.onnx", gz_bytes: 1_936_861, sha256: "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13" };

/// Spoken language detector shared by all packs.
pub const LID: Artifact = Artifact { file: "tinylid.bin", gz_bytes: 3_877_996, sha256: "40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876" };

/// Most widely spoken languages first, the rest alphabetically.
pub const PACKS: &[PackSpec] = &[
    PackSpec {
        name: "en-ru-uk",
        title: "English, Russian, Ukrainian",
        languages: &["en", "ru", "uk"],
        artifact: Artifact { file: "en-ru-uk.tzf", gz_bytes: 33_400_935, sha256: "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53" },
    },
    PackSpec {
        name: "en-es-it-pt",
        title: "English, Spanish, Italian, Portuguese",
        languages: &["en", "es", "it", "pt"],
        artifact: Artifact { file: "en-es-it-pt.tzf", gz_bytes: 32_201_841, sha256: "7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20" },
    },
    PackSpec {
        name: "fr-de",
        title: "French, German",
        languages: &["fr", "de"],
        artifact: Artifact { file: "fr-de.tzf", gz_bytes: 32_274_593, sha256: "bad824503ae2250abab9004e36e863746e540209e01200a2294314e185a6b226" },
    },
    PackSpec {
        name: "zh",
        title: "Chinese",
        languages: &["zh-Hans", "zh-Hant"],
        artifact: Artifact { file: "zh.tzf", gz_bytes: 37_248_428, sha256: "533cd1ccf30fc6f4e0308dfa81f80f0323bacc51a927c1850a24e7a8e176bb59" },
    },
    PackSpec {
        name: "ja",
        title: "Japanese",
        languages: &["ja", "ja-Hira", "ja-Kana"],
        artifact: Artifact { file: "ja.tzf", gz_bytes: 38_764_152, sha256: "a45ae9ceefd835f445129186d305162ee40a2c7603b2c8bd762e4a51cbb303d7" },
    },
    PackSpec {
        name: "ko",
        title: "Korean",
        languages: &["ko"],
        artifact: Artifact { file: "ko.tzf", gz_bytes: 37_771_646, sha256: "90628502ceb88b0d06f7d47a0d01f2a2c5be7ff5df940050c8a58837396a24f0" },
    },
    PackSpec {
        name: "ar",
        title: "Arabic",
        languages: &["ar", "ar-EG", "ar-Levantine", "ar-Gulf", "ar-IQ", "ar-MA", "ar-DZ", "ar-TN", "ar-LY", "ar-SD", "ar-YE", "ar-MR"],
        artifact: Artifact { file: "ar.tzf", gz_bytes: 31_288_180, sha256: "ab77dcb6a17fd2b4b0d0ecf1534f6b1147ab28dbabcd6e5a4c4340bdd5eeb4e3" },
    },
    PackSpec {
        name: "hi-mr-ur",
        title: "Hindi, Marathi, Urdu",
        languages: &["hi", "hi-Deva", "mr", "mr-Deva", "ur"],
        artifact: Artifact { file: "hi-mr-ur.tzf", gz_bytes: 31_845_582, sha256: "e3e961db0dfb0fc7508b70015280a1e7aae97d5a458840ca08b7d475e59a94ed" },
    },
    PackSpec {
        name: "tr-az",
        title: "Turkish, Azerbaijani",
        languages: &["tr", "az"],
        artifact: Artifact { file: "tr-az.tzf", gz_bytes: 31_313_496, sha256: "8c24de3262e4615cb0734a32be7ebf9e48eaddf60d9a9bfd4f95d16bb0691a78" },
    },
    PackSpec {
        name: "pl-cs-sk",
        title: "Polish, Czech, Slovak",
        languages: &["pl", "cs", "sk"],
        artifact: Artifact { file: "pl-cs-sk.tzf", gz_bytes: 31_813_763, sha256: "66ecf9a7b787e9dc77e8b1eb56357e38f309101ea8c531825b34961f8da891fd" },
    },
    PackSpec {
        name: "nl-sv-no-da-is-af",
        title: "Dutch, Swedish, Norwegian, Danish, Icelandic, Afrikaans",
        languages: &["nl", "sv", "no-Bokmål", "no-Nynorsk", "da", "is", "af"],
        artifact: Artifact { file: "nl-sv-no-da-is-af.tzf", gz_bytes: 38_278_216, sha256: "f3953e13b986071c11fc333ae6d9ca973fc0a67e9364fb5203e4ac7082e8d234" },
    },
    PackSpec {
        name: "id-ms",
        title: "Indonesian, Malay",
        languages: &["id", "ms"],
        artifact: Artifact { file: "id-ms.tzf", gz_bytes: 31_307_736, sha256: "5f4dc3a9a59b4ffbac3dfcef3cbd487c1859cb3967f38c1400e7a85230ae7eac" },
    },
    PackSpec {
        name: "vi",
        title: "Vietnamese",
        languages: &["vi"],
        artifact: Artifact { file: "vi.tzf", gz_bytes: 36_794_068, sha256: "57435cb0ccc03aabd571b15fe550dcb5474f7abc75d4e7f541aaa7d5cf6d25fe" },
    },
    PackSpec {
        name: "am",
        title: "Amharic",
        languages: &["am"],
        artifact: Artifact { file: "am.tzf", gz_bytes: 36_730_123, sha256: "51a75b6df8bdc1b1d220015c5a9849499dfe63b8e1c59b7e9d4fa5777f6bb827" },
    },
    PackSpec {
        name: "be",
        title: "Belarusian",
        languages: &["be"],
        artifact: Artifact { file: "be.tzf", gz_bytes: 36_771_925, sha256: "550c75a2e67f7d9a8f9a294a30d174ea3d4e6823035ce7905581f034c406f744" },
    },
    PackSpec {
        name: "bg-sr-hr-bs-sl-mk",
        title: "Bulgarian, Serbian, Croatian, Bosnian, Slovenian, Macedonian",
        languages: &["bg", "sr", "sr_latn", "hr", "bs", "sl", "mk"],
        artifact: Artifact { file: "bg-sr-hr-bs-sl-mk.tzf", gz_bytes: 36_792_910, sha256: "5a0818f88129b4ca15a6e5684901329a056661d9b8b8025d69ac8bb242d9d189" },
    },
    PackSpec {
        name: "bn",
        title: "Bengali",
        languages: &["bn"],
        artifact: Artifact { file: "bn.tzf", gz_bytes: 35_834_382, sha256: "acf676cdf33b97072f83224a5af7af105f1a4d86d7e448b6a4afc5d387cba791" },
    },
    PackSpec {
        name: "el",
        title: "Greek",
        languages: &["el"],
        artifact: Artifact { file: "el.tzf", gz_bytes: 35_845_004, sha256: "d3f8672c1908d2bcc34c92ee33b32ea89deea0c0e94559b923d5b4a7f3cc2361" },
    },
    PackSpec {
        name: "en-fa",
        title: "English, Persian",
        languages: &["en", "fa"],
        artifact: Artifact { file: "en-fa.tzf", gz_bytes: 30_111_631, sha256: "026ec5da9f9eede7619f2c18e1fe2766a389dd6368f998572d2edc7cb9e36411" },
    },
    PackSpec {
        name: "en-km",
        title: "English, Khmer",
        languages: &["en", "km"],
        artifact: Artifact { file: "en-km.tzf", gz_bytes: 30_127_841, sha256: "3c967ecf85208ef859f8610084df306b844f01a82f072aeda1413f960774d590" },
    },
    PackSpec {
        name: "fa",
        title: "Persian",
        languages: &["fa"],
        artifact: Artifact { file: "fa.tzf", gz_bytes: 35_815_690, sha256: "88dce8f9af55e337f325834222808017fe5764a35e5a8ac52375b4779808e71f" },
    },
    PackSpec {
        name: "gu-bn-pa-si-or-as",
        title: "Gujarati, Bengali, Punjabi, Sinhala, Odia, Assamese",
        languages: &["gu", "bn", "pa", "si", "or", "as"],
        artifact: Artifact { file: "gu-bn-pa-si-or-as.tzf", gz_bytes: 38_290_793, sha256: "5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d" },
    },
    PackSpec {
        name: "he",
        title: "Hebrew",
        languages: &["he"],
        artifact: Artifact { file: "he.tzf", gz_bytes: 37_799_563, sha256: "dcda824d137c690816796803af6dfccaab82beb3a1d9387e446803b12aa2d365" },
    },
    PackSpec {
        name: "hu-fi-et",
        title: "Hungarian, Finnish, Estonian",
        languages: &["hu", "fi", "et"],
        artifact: Artifact { file: "hu-fi-et.tzf", gz_bytes: 37_774_766, sha256: "1a9748a89206e1dd0d34111d36e9c26e6ce81118da9258287601adcaaebca353" },
    },
    PackSpec {
        name: "ka-hy",
        title: "Georgian, Armenian",
        languages: &["ka", "hy"],
        artifact: Artifact { file: "ka-hy.tzf", gz_bytes: 36_813_389, sha256: "28977ea8f4dae34968e1bc8f717dc8c34773fdbad97e5991c4fa369e22e5d73b" },
    },
    PackSpec {
        name: "kk-ky",
        title: "Kazakh, Kyrgyz",
        languages: &["kk", "ky"],
        artifact: Artifact { file: "kk-ky.tzf", gz_bytes: 37_766_858, sha256: "9af0bc3bb49824d7c5e02a9f81118b19d5d8984af75479a8ab18e8e0ccc7bd12" },
    },
    PackSpec {
        name: "ku",
        title: "Kurdish",
        languages: &["ku-Kurmanji", "ku-Sorani"],
        artifact: Artifact { file: "ku.tzf", gz_bytes: 36_787_158, sha256: "142e1985f19571e75761fecd7d40d27d67f6c21090e4245cdebbb28205b08ae8" },
    },
    PackSpec {
        name: "lt-lv",
        title: "Lithuanian, Latvian",
        languages: &["lt", "lv"],
        artifact: Artifact { file: "lt-lv.tzf", gz_bytes: 36_807_639, sha256: "908d833e27a77289c20ff114b9567e45836d33eb7b79af037df649906b7d6991" },
    },
    PackSpec {
        name: "mn",
        title: "Mongolian",
        languages: &["mn"],
        artifact: Artifact { file: "mn.tzf", gz_bytes: 36_715_471, sha256: "4ad0c074a4996f2e7de27a96504b5967fb53dc218b1c701c7c7b34d87f50f295" },
    },
    PackSpec {
        name: "my",
        title: "Burmese",
        languages: &["my"],
        artifact: Artifact { file: "my.tzf", gz_bytes: 35_838_550, sha256: "d0deec7b8c745e5f66424c3b98e745d300b0c5f881372a040216dfcbdffda7ce" },
    },
    PackSpec {
        name: "ro-sq",
        title: "Romanian, Albanian",
        languages: &["ro", "sq"],
        artifact: Artifact { file: "ro-sq.tzf", gz_bytes: 36_809_390, sha256: "3ded1e7a2330cf38ebabbf1521d90f91ab6f3c32fbf01be009910fc190546d91" },
    },
    PackSpec {
        name: "ta-te-kn-ml",
        title: "Tamil, Telugu, Kannada, Malayalam",
        languages: &["ta", "te", "kn", "ml"],
        artifact: Artifact { file: "ta-te-kn-ml.tzf", gz_bytes: 38_749_394, sha256: "650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853" },
    },
    PackSpec {
        name: "tg",
        title: "Tajik",
        languages: &["tg"],
        artifact: Artifact { file: "tg.tzf", gz_bytes: 36_742_394, sha256: "362f72d70df36b7c7dfeb78b440165d2c3035468dcb39eed0997aa371ebe2f69" },
    },
    PackSpec {
        name: "th-lo",
        title: "Thai, Lao",
        languages: &["th", "lo"],
        artifact: Artifact { file: "th-lo.tzf", gz_bytes: 36_804_870, sha256: "0293cfe94a3a344c308365e348570427d6436f7bcc737da961d69eedc4c2b7d8" },
    },
    PackSpec {
        name: "tk",
        title: "Turkmen",
        languages: &["tk"],
        artifact: Artifact { file: "tk.tzf", gz_bytes: 36_778_359, sha256: "17c8a03f92f6a80f3d20536fea81b685b8fe801f7b2226c767cf0f27fb27c967" },
    },
    PackSpec {
        name: "tt-ba",
        title: "Tatar, Bashkir",
        languages: &["tt", "ba"],
        artifact: Artifact { file: "tt-ba.tzf", gz_bytes: 37_754_681, sha256: "3417ec872ce7cd9fff0935534a01d788d05b66d5c3e1b6c84f2b46d020442052" },
    },
    PackSpec {
        name: "uz",
        title: "English, Uzbek",
        languages: &["en", "uz-Latn", "uz-Latin-Russian", "uz-Cyrl"],
        artifact: Artifact { file: "uz.tzf", gz_bytes: 34_192_838, sha256: "28593eb4d94907077162a508c3953913e25ee1ae7e1c49888812e86e4a955546" },
    },
    PackSpec {
        name: "yue",
        title: "Cantonese",
        languages: &["yue"],
        artifact: Artifact { file: "yue.tzf", gz_bytes: 39_728_127, sha256: "8e7cce5aed5c546930259bb7f0eb5073b72194c2a403775b5b30e00c32fec29e" },
    },
];

pub fn find_pack(name: &str) -> Option<&'static PackSpec> {
    PACKS.iter().find(|pack| pack.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn catalog_entries_are_unique_and_well_formed() {
        let names: HashSet<_> = PACKS.iter().map(|pack| pack.name).collect();
        assert_eq!(names.len(), PACKS.len());
        assert_eq!(PACKS.len(), 38);

        let artifacts = PACKS.iter().map(|pack| pack.artifact).chain([VAD, LID]);
        for artifact in artifacts {
            assert_eq!(artifact.sha256.len(), 64, "{}", artifact.file);
            assert!(artifact.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(artifact.gz_bytes > 0);
        }
        for pack in PACKS {
            assert_eq!(pack.artifact.file, format!("{}.tzf", pack.name));
            assert!(!pack.languages.is_empty());
        }
    }

    /// Pinned sources can disappear, which breaks every download.
    #[tokio::test]
    #[ignore = "needs network"]
    async fn published_files_are_available() {
        let client = reqwest::Client::new();
        let mut problems = Vec::new();
        for artifact in PACKS.iter().map(|pack| pack.artifact).chain([VAD, LID]) {
            let url = format!("{}/{}.gz", BASE_URL, artifact.file);
            let response = client.get(&url).send().await.unwrap();
            if !response.status().is_success()
                || response.content_length() != Some(artifact.gz_bytes)
            {
                problems.push(format!("{} {:?} {}", response.status(), response.content_length(), url));
            }
        }
        assert!(problems.is_empty(), "{:#?}", problems);
    }

    #[test]
    fn ui_languages_collapse_variants_and_keep_nynorsk() {
        let codes = |name: &str| find_pack(name).unwrap().ui_languages();
        assert_eq!(codes("en-ru-uk"), ["en", "ru", "uk"]);
        assert_eq!(codes("zh"), ["zh"]);
        assert_eq!(codes("uz"), ["en", "uz"]);
        assert_eq!(codes("bg-sr-hr-bs-sl-mk"), ["bg", "sr", "hr", "bs", "sl", "mk"]);
        assert_eq!(codes("nl-sv-no-da-is-af"), ["nl", "sv", "no", "nn", "da", "is", "af"]);
    }

    #[test]
    fn unknown_pack_is_not_found() {
        assert!(find_pack("parakeet-tdt-0.6b-v3-int8").is_none());
        assert!(find_pack("").is_none());
    }
}
