//! The local models beside Whisper: NVIDIA's Parakeet and Canary and Useful Sensors' Moonshine, as the GGUF files
//! transcribe.cpp (transcriber.rs) reads. The rows are those of T3 Code's catalog at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc (apps/server/src/speech/catalog.json, made from @handy-computer/models):
//! pinned to a revision of their repository on Hugging Face, with the license the model is published under. The marks
//! come from that catalog's measurements, on a scale that gives its Whisper models the marks the CLI gives them.

use super::Known;

pub(in crate::speech) struct Gguf {
    pub model: Known,
    pub revision: &'static str,
    pub license: &'static str,
    /// The languages it hears, the codes apart by a space.
    pub languages: &'static str,
    /// It tells the language by itself.
    pub detects: bool,
    /// It can write English of what was said in another of its languages.
    pub translates: bool,
}

impl Gguf {
    pub(in crate::speech) fn file_name(&self) -> String {
        format!("{}-Q8_0.gguf", self.model.name)
    }

    pub(super) fn repository(&self) -> String {
        format!("handy-computer/{}-gguf", self.model.name)
    }

    pub(super) fn url(&self) -> String {
        format!("https://huggingface.co/{}/resolve/{}/{}", self.repository(), self.revision, self.file_name())
    }

    pub(in crate::speech) fn family(&self) -> &'static str {
        ["Parakeet", "Canary", "Moonshine"].into_iter().find(|family| self.model.name.contains(&family.to_lowercase())).unwrap_or("Speech")
    }

    /// The language the model listens for when `asked` is chosen, as in T3 Code: its only one, the one asked for, the
    /// one it hears (`auto`), or English.
    pub(in crate::speech) fn language(&self, asked: &str) -> &str {
        let mut listed = self.languages.split(' ');
        if !self.languages.contains(' ') {
            return self.languages;
        }
        let asked = asked.split('-').next().unwrap_or_default();
        listed.find(|code| code.eq_ignore_ascii_case(asked)).unwrap_or(if self.detects { "auto" } else { "en" })
    }
}

pub(in crate::speech) fn gguf(name: &str) -> Option<&'static Gguf> {
    GGUF.iter().find(|gguf| gguf.model.name == name)
}

#[rustfmt::skip]
pub(super) static GGUF: [Gguf; 22] = [
    Gguf { model: Known { name: "parakeet-unified-en-0.6b", bytes: 731357568, sha256: "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795", speed: 5, accuracy: 5 }, revision: "7e948f21b7bdbac698d3318db9d350f1096f3b6c", license: "NVIDIA Open Model License", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "parakeet-ultra", bytes: 740363168, sha256: "007a59761e9258779f189df396b50d12b83bb5b79e66df4b955c230d2f2a0a59", speed: 5, accuracy: 4 }, revision: "39eeb55181f0d354fd934f06e92fd8d5037fed8e", license: "CC BY 4.0", languages: "en de fr es it pt ru uk hr sl lv lt et fi sv da nl pl cs sk hu ro bg el mt", detects: true, translates: false },
    Gguf { model: Known { name: "parakeet-tdt-0.6b-v3", bytes: 739508576, sha256: "5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7", speed: 5, accuracy: 4 }, revision: "85ac09ea12fc4b1112fa76810059364bc6adc9de", license: "CC BY 4.0", languages: "bg hr cs da nl en et fi fr de el hu it lv lt mt pl pt ro ru sk sl es sv uk", detects: true, translates: false },
    Gguf { model: Known { name: "parakeet-tdt-0.6b-v2", bytes: 729574912, sha256: "f0d0e99cebb6d3b83f1f7069b82b5d3c2e39a54545b0da039cb4bafd9c4e5caa", speed: 5, accuracy: 4 }, revision: "07cee0616125a08ef619729bb47f40ef747e4bc4", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "parakeet-tdt_ctc-110m", bytes: 135373280, sha256: "7dd44c74a331d788a4e5f8b16913b3feb29ced22cf5613aad0e0f6cd30516296", speed: 5, accuracy: 3 }, revision: "9d66d34f9e1594075c5dd72c90c0f4c321b29f21", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "multitalker-parakeet-streaming-0.6b-v1", bytes: 873443456, sha256: "cf83cedc6777d2528a4d2a8a4bf476174ef7e5c65b86bc6c955f4cc9f5951ac5", speed: 5, accuracy: 3 }, revision: "d9ed2931bc10058f79809bd88139a27c2ef09a53", license: "NVIDIA Open Model License", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "parakeet-ctc-0.6b", bytes: 722271424, sha256: "e47ae86c1b34dbaf054334592575c29aee7de3546e75d1f0ccee05904c5c49ae", speed: 5, accuracy: 3 }, revision: "cdc56f0467ec675a9509a46ef2e83f4c9e49af94", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "parakeet-ctc-1.1b", bytes: 1259869216, sha256: "4f66c66bdef2c6901384a218a01d8a614698010e880bbdfe44f3bcf0b11ae0f2", speed: 4, accuracy: 3 }, revision: "a9607fbeb480b4a66a3e8bd77efc490e8410cdd4", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "parakeet-primeline", bytes: 739508640, sha256: "dbd1ec2985aea64d16550a0068ea9153c0bc01955bf2a5c18b74ca213546d3cd", speed: 5, accuracy: 4 }, revision: "90880dc372f8cc0025ae7a08d2c887278124a538", license: "CC BY 4.0", languages: "bg hr cs da nl en et fi fr de el hu it lv lt mt pl pt ro ru sk sl es sv uk", detects: true, translates: false },
    Gguf { model: Known { name: "parakeet-rnnt-0.6b", bytes: 729687456, sha256: "06da5ba773736984e0513037b27ff9300e95c55eaa2b79dbc688efc34b25df51", speed: 5, accuracy: 4 }, revision: "6001ebcc1c64dd821cf70b7b4ffdd4d18097760a", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "parakeet-rnnt-1.1b", bytes: 1267285248, sha256: "e1918556aa0e2b857c12cb365cff4f33b0f1cbcc0e0769499ec38948c8363775", speed: 4, accuracy: 4 }, revision: "58c3f5108699a6aba6d6dbb21f8fa153fe7d3f62", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "parakeet-tdt_ctc-1.1b", bytes: 1267288320, sha256: "56e826b96d0a625eb41f18d8f51d8600e8ec5959bf5278fe3929e5efefe787d6", speed: 4, accuracy: 4 }, revision: "f1ea20171bfb7a1741e8b695d02e0a9bb2855996", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "parakeet-tdt-1.1b", bytes: 1267288736, sha256: "8479e1ed0b7244e293ed81f547c69074a38c00e17511d8ecae2d273bc7b2ceda", speed: 4, accuracy: 4 }, revision: "8c21810615694c53a4f4745996190fcca880f8e5", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "canary-180m-flash", bytes: 218447648, sha256: "f942ab746040b531a29ab78ca3afc8dc9564efd8e4c942b5541e53644be9c408", speed: 5, accuracy: 3 }, revision: "46b86384d1db59108d6e060a0fc00924cb58499f", license: "CC BY 4.0", languages: "en de es fr", detects: false, translates: true },
    Gguf { model: Known { name: "canary-1b-v2", bytes: 1144290016, sha256: "224f83d1bc487b3303b495a7d6874912fdece93de19d1a04b550829c30a5d289", speed: 4, accuracy: 4 }, revision: "58d13c2c0102229aad45f7e19a77ddc42b41dd9a", license: "CC BY 4.0", languages: "bg hr cs da nl en et fi fr de el hu it lv lt mt pl pt ro sk sl es sv ru uk", detects: false, translates: true },
    Gguf { model: Known { name: "canary-qwen-2.5b", bytes: 2797548928, sha256: "d89aad1285d5bd5aa441c464d3a4cf37bd5474f70705408e71558d8627415b34", speed: 2, accuracy: 5 }, revision: "3370d4e2f28cc70eea79dfc9f2f43fb91eef3163", license: "CC BY 4.0", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "canary-1b-flash", bytes: 1048131424, sha256: "b23202a996d716c8d90c2c0da708ef72c9d340eda0e90c9e4a4436064de980ea", speed: 4, accuracy: 4 }, revision: "bd27c7ef67ca6347ae2f729a130658466beecc85", license: "CC BY 4.0", languages: "en de es fr", detects: false, translates: true },
    Gguf { model: Known { name: "moonshine-base", bytes: 77476480, sha256: "7f0027dfd857d310b63a85ef57cadf183da712cc374f85a648f8bc18aaa2efc8", speed: 5, accuracy: 1 }, revision: "3ef112378a8cf46ac8b278d9bfa2d15c846704b8", license: "MIT", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "moonshine-streaming-medium", bytes: 295793568, sha256: "f7c9564249b508f6012927ec4f9e536087da53a7047f858ca9975bea5f75299e", speed: 4, accuracy: 2 }, revision: "c722a9455a40a1844c3d25267dc84eff61d8dd84", license: "MIT", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "moonshine-streaming-small", bytes: 198506848, sha256: "d03670f69629b649085d0f44a63d97668b4119117cc9611a4e4ad94341713dfc", speed: 5, accuracy: 2 }, revision: "41444173ed8210852a883e046fadcfba3e7bfbae", license: "MIT", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "moonshine-streaming-tiny", bytes: 50462816, sha256: "930e4622ad3a24158b91406c30c977fa6a26b34cb32d6ac3e57cfb23383a869e", speed: 5, accuracy: 1 }, revision: "85ddff612fa3a2cf40b2f745abcfa90ef82f293b", license: "MIT", languages: "en", detects: false, translates: false },
    Gguf { model: Known { name: "moonshine-tiny", bytes: 35466912, sha256: "2fd348d7b38f97d309cc3ec6848f3f57f537b80244950f07d2637e463f95a3a1", speed: 5, accuracy: 1 }, revision: "f5c11906eba3f44cf305eed30feb9cbfb0b4b9d0", license: "MIT", languages: "en", detects: false, translates: false },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_family_is_listed_with_a_pinned_file_and_a_license() {
        let mut names = std::collections::HashSet::new();
        for gguf in &GGUF {
            let Known { name, bytes, sha256, speed, accuracy } = gguf.model;
            assert!(names.insert(name), "{name} twice");
            assert!(crate::speech::plain(name, 64), "{name}");
            assert!(bytes > 0 && u32::try_from(bytes).is_ok(), "{name}");
            let hex = |text: &str, length: usize| text.len() == length && text.chars().all(|ch| ch.is_ascii_hexdigit());
            assert!(hex(sha256, 64) && hex(gguf.revision, 40), "{name}");
            assert!((1..=5).contains(&speed) && (1..=5).contains(&accuracy), "{name}");
            assert!(["MIT", "CC BY 4.0", "NVIDIA Open Model License"].contains(&gguf.license), "{name}");
            assert!(gguf.languages.split(' ').any(|code| code == "en"), "{name}");
        }
        for family in ["Parakeet", "Canary", "Moonshine"] {
            assert!(GGUF.iter().any(|gguf| gguf.family() == family), "{family}");
        }
        let tiny = gguf("moonshine-tiny").unwrap();
        assert_eq!(tiny.url(), "https://huggingface.co/handy-computer/moonshine-tiny-gguf/resolve/f5c11906eba3f44cf305eed30feb9cbfb0b4b9d0/moonshine-tiny-Q8_0.gguf");
    }

    #[test]
    fn a_model_listens_for_a_language_it_knows() {
        let heard = |name: &str, asked: &str| gguf(name).unwrap().language(asked);
        // One language: that one, whatever was asked.
        assert_eq!((heard("moonshine-tiny", "pl"), heard("moonshine-tiny", "auto")), ("en", "en"));
        // One that tells the language gets the one asked for, or tells it.
        assert_eq!(
            (heard("parakeet-tdt-0.6b-v3", "pl"), heard("parakeet-tdt-0.6b-v3", "pt-BR"), heard("parakeet-tdt-0.6b-v3", "ja"), heard("parakeet-tdt-0.6b-v3", "auto")),
            ("pl", "pt", "auto", "auto")
        );
        // One that cannot is told English.
        assert_eq!((heard("canary-180m-flash", "de"), heard("canary-180m-flash", "auto"), heard("canary-180m-flash", "pl")), ("de", "en", "en"));
    }
}
