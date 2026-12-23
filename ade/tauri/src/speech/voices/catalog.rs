//! The local voices the app offers to read with, and audio.cpp, the library that runs them (speech/speaker.rs). The
//! rows are those of T3 Code's apps/server/src/speech/LocalSpeechSynthesis.ts and packages/audio-cpp/src/runtime.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc (Copyright 2026 T3 Tools Inc., MIT): Kokoro, Qwen3-TTS, Piper, Kitten TTS
//! and Pocket TTS, each file with its published size and SHA-256.
//!
//! What each is published under, checked 2026-12-23: Kokoro, Qwen3-TTS and Kitten TTS Mini Apache-2.0; Pocket TTS and
//! the voices of it listed here CC BY 4.0 (Kyutai; Alba MacKenna and the VCTK corpus); Piper MIT, its voice made from
//! recordings that Lessac Technologies licenses for research; the recordings Qwen3-TTS 0.6B imitates CC BY 4.0
//! (LibriTTS-R); audio.cpp Apache-2.0 with eSpeak NG in it, GPL-3.0 as this app is. Kitten TTS 2 is left out: its
//! license ends for a company over a million dollars of revenue.

pub(in crate::speech) struct Voice {
    pub(in crate::speech) id: &'static str,
    pub(super) name: &'static str,
    /// The size and SHA-256 of its own file; None for a voice inside its model.
    pub(super) file: Option<(u64, &'static str)>,
    /// What the speaker says in that file, when the model imitates a recording.
    pub(super) said: Option<&'static str>,
}

pub(in crate::speech) struct Model {
    pub(super) id: &'static str,
    pub(super) name: &'static str,
    /// Its file in `REPOSITORY`.
    pub(super) path: &'static str,
    pub(super) bytes: u64,
    pub(super) sha256: &'static str,
    /// The languages its voices speak, the codes apart by a space.
    pub(super) languages: &'static str,
    pub(super) license: &'static str,
    /// It reads through eSpeak, whose data comes with it.
    pub(super) espeak: bool,
    /// The first is the one a device starts with.
    pub(in crate::speech) voices: &'static [Voice],
}

/// The model that finds each word in a sound, so the word marked is the word heard whatever voice says it: Meta's MMS
/// forced aligner, made smaller by audio.cpp's converter. It is no voice, and has none.
///
/// CC BY-NC 4.0, checked 2026-12-23: the page says that it is for non-commercial use. It is not part of the app, which
/// only fetches it for a user who asks.
pub(super) static WORD_TIMING: Model = Model {
    id: "word-timing",
    name: "Word timing",
    path: "mms-forced-aligner-q4_k.gguf",
    bytes: 205171744,
    sha256: "fe9fddf7040a98e3ed5d8792663556b1d35d58f82790917ed600367a6ec1e9c3",
    languages: "",
    license: "CC BY-NC 4.0",
    espeak: false,
    voices: &[],
};
/// Its repository and the revision of it.
pub(super) const WORD_TIMING_SOURCE: (&str, &str) = ("yashsingh1/mms-forced-aligner-gguf", "27a009eb567352da0f88adc3e4c02184dd8fe9fe");

pub(super) const REPOSITORY: &str = "audio-cpp/audio.cpp-gguf";
pub(super) const REVISION: &str = "dac3915042a8ddfbb79f87b108214fda57e4b753";
/// The release of the library, and of the recordings Qwen3-TTS imitates.
pub(super) const RELEASES: &str = "https://github.com/pingdotgg/audio.cpp/releases/download";
pub(super) const VERSION: &str = "t3-2026.11.30";
pub(super) const RECORDINGS: &str = "t3-2026.11.17";
pub(super) const ESPEAK: (u64, &str) = (18383744, "aff34e02fb5c437fe6d8c08ca20b1b1ee2899c40f575e7869681f4244c9fa135");

/// A build of audio.cpp: its archive, and the library in it.
#[derive(Clone, Copy)]
pub(super) struct Runtime {
    pub(super) archive: &'static str,
    pub(super) bytes: u64,
    pub(super) sha256: &'static str,
    pub(super) library: &'static str,
    pub(super) library_sha256: &'static str,
    /// What it runs a model on when the computer has it; each can also run on the processor.
    pub(super) backend: &'static str,
}

/// The build for this system and processor; None for one there is no build for.
pub(super) fn runtime() -> Option<Runtime> {
    RUNTIMES.iter().find(|(system, processor, _)| (*system, *processor) == (std::env::consts::OS, std::env::consts::ARCH)).map(|(.., runtime)| *runtime)
}

#[rustfmt::skip]
static RUNTIMES: [(&str, &str, Runtime); 6] = [
    ("macos", "aarch64", Runtime { archive: "macos-arm64-metal.tar.gz", bytes: 16899419, sha256: "0951913d94916b74bae1d192bfd1a5abf88cff6bf28eec00fd20116c1e26ae08", library: "libs/libaudiocpp.0.1.0.dylib", library_sha256: "a118dae02160960e9279a0e8167d5f6cbcd844fbb6d9dec8a9018628460a78af", backend: "metal" }),
    ("macos", "x86_64", Runtime { archive: "macos-x64-cpu.tar.gz", bytes: 18015764, sha256: "90a2ce0cbd12fc5beeaf418a020b6a7aa97165f780c4052484b10a139c0f43f3", library: "libs/libaudiocpp.0.1.0.dylib", library_sha256: "7128a055f38f32d2e4ae61def1a318da2c50938036ee26f79f256bad10311f2b", backend: "cpu" }),
    ("linux", "x86_64", Runtime { archive: "linux-x64-vulkan.tar.gz", bytes: 49079881, sha256: "9d692b5b190dc7da6cb7fbc01bbe9dea1c874e288751a91d392aebb11e3d109a", library: "libs/libaudiocpp.so.0.1.0", library_sha256: "a1376ae234fa2c0a1b4145e9191022e609449e1ea9b38e2c6c4ba2a70997fed4", backend: "vulkan" }),
    ("linux", "aarch64", Runtime { archive: "linux-arm64-vulkan.tar.gz", bytes: 42474999, sha256: "0abd626817ef0bfed1496f27d0544053427e9168dc531d1d6a6813112fafa12c", library: "libs/libaudiocpp.so.0.1.0", library_sha256: "bfce08165263881e85a732e5a2fcb36ca0d811b9fdefcd732055a440f1e64019", backend: "vulkan" }),
    ("windows", "x86_64", Runtime { archive: "windows-x64-vulkan.zip", bytes: 36031915, sha256: "c6f7e023d869d4d353bb7f42b7086ceda778ed5259adb1caccb723aa03a293ff", library: "libs/audiocpp.dll", library_sha256: "37633426dc12b2fb9ed186ada9cf867c81f6ac8e905073255b5eb5acd6e13209", backend: "vulkan" }),
    ("windows", "aarch64", Runtime { archive: "windows-arm64-vulkan.zip", bytes: 36353028, sha256: "45786c59126358fa3d7539f27857585dde5d6ba1f94339e77e6742abe9a83c1e", library: "libs/audiocpp.dll", library_sha256: "ab7db4e39becd5396264f3666cba85bfbcf7f9390acb580c4e49902f1f1a25fb", backend: "vulkan" }),
];

#[rustfmt::skip]
pub(super) static MODELS: [Model; 12] = [
    Model { id: "kokoro-82m", name: "Kokoro", path: "Kokoro-82M-GGUF/kokoro-82m-q8_0.gguf", bytes: 189550976, sha256: "9a4ca6176460cdc8c7845b804c0bbe85a4791ee3ffff568a3fdadbb708c63f47", languages: "en es fr hi it pt", license: "Apache-2.0", espeak: true, voices: &[
        Voice { id: "af_heart", name: "Heart (US)", file: None, said: None },
        Voice { id: "af_alloy", name: "Alloy (US)", file: None, said: None },
        Voice { id: "af_aoede", name: "Aoede (US)", file: None, said: None },
        Voice { id: "af_bella", name: "Bella (US)", file: None, said: None },
        Voice { id: "af_jessica", name: "Jessica (US)", file: None, said: None },
        Voice { id: "af_kore", name: "Kore (US)", file: None, said: None },
        Voice { id: "af_nicole", name: "Nicole (US)", file: None, said: None },
        Voice { id: "af_nova", name: "Nova (US)", file: None, said: None },
        Voice { id: "af_river", name: "River (US)", file: None, said: None },
        Voice { id: "af_sarah", name: "Sarah (US)", file: None, said: None },
        Voice { id: "af_sky", name: "Sky (US)", file: None, said: None },
        Voice { id: "am_adam", name: "Adam (US)", file: None, said: None },
        Voice { id: "am_echo", name: "Echo (US)", file: None, said: None },
        Voice { id: "am_eric", name: "Eric (US)", file: None, said: None },
        Voice { id: "am_fenrir", name: "Fenrir (US)", file: None, said: None },
        Voice { id: "am_liam", name: "Liam (US)", file: None, said: None },
        Voice { id: "am_michael", name: "Michael (US)", file: None, said: None },
        Voice { id: "am_onyx", name: "Onyx (US)", file: None, said: None },
        Voice { id: "am_puck", name: "Puck (US)", file: None, said: None },
        Voice { id: "am_santa", name: "Santa (US)", file: None, said: None },
        Voice { id: "bf_alice", name: "Alice (UK)", file: None, said: None },
        Voice { id: "bf_emma", name: "Emma (UK)", file: None, said: None },
        Voice { id: "bf_isabella", name: "Isabella (UK)", file: None, said: None },
        Voice { id: "bf_lily", name: "Lily (UK)", file: None, said: None },
        Voice { id: "bm_daniel", name: "Daniel (UK)", file: None, said: None },
        Voice { id: "bm_fable", name: "Fable (UK)", file: None, said: None },
        Voice { id: "bm_george", name: "George (UK)", file: None, said: None },
        Voice { id: "bm_lewis", name: "Lewis (UK)", file: None, said: None },
        Voice { id: "ef_dora", name: "Dora (Español)", file: None, said: None },
        Voice { id: "em_alex", name: "Alex (Español)", file: None, said: None },
        Voice { id: "em_santa", name: "Santa (Español)", file: None, said: None },
        Voice { id: "ff_siwis", name: "Siwis (Français)", file: None, said: None },
        Voice { id: "hf_alpha", name: "Alpha (हिन्दी)", file: None, said: None },
        Voice { id: "hf_beta", name: "Beta (हिन्दी)", file: None, said: None },
        Voice { id: "hm_omega", name: "Omega (हिन्दी)", file: None, said: None },
        Voice { id: "hm_psi", name: "Psi (हिन्दी)", file: None, said: None },
        Voice { id: "if_sara", name: "Sara (Italiano)", file: None, said: None },
        Voice { id: "im_nicola", name: "Nicola (Italiano)", file: None, said: None },
        Voice { id: "pf_dora", name: "Dora (Português)", file: None, said: None },
        Voice { id: "pm_alex", name: "Alex (Português)", file: None, said: None },
        Voice { id: "pm_santa", name: "Santa (Português)", file: None, said: None },
    ] },
    Model { id: "qwen3-tts-1.7b", name: "Qwen3-TTS 1.7B", path: "Qwen3-TTS-12Hz-1.7B-CustomVoice-GGUF/qwen3-tts-12hz-1.7b-customvoice-q8_0.gguf", bytes: 2817055200, sha256: "c8ac3f94b6e73f137c0e7ecc9270bc8faec7a476ff799b87e48844d1d0987ac3", languages: "en zh ja ko de fr ru pt es it", license: "Apache-2.0", espeak: false, voices: &[
        Voice { id: "Ryan", name: "Ryan", file: None, said: None },
        Voice { id: "Aiden", name: "Aiden", file: None, said: None },
        Voice { id: "Vivian", name: "Vivian", file: None, said: None },
        Voice { id: "Serena", name: "Serena", file: None, said: None },
        Voice { id: "Uncle_Fu", name: "Uncle Fu", file: None, said: None },
        Voice { id: "Dylan", name: "Dylan", file: None, said: None },
        Voice { id: "Eric", name: "Eric", file: None, said: None },
        Voice { id: "Ono_Anna", name: "Ono Anna", file: None, said: None },
        Voice { id: "Sohee", name: "Sohee", file: None, said: None },
    ] },
    Model { id: "qwen3-tts-0.6b", name: "Qwen3-TTS 0.6B", path: "Qwen3-TTS-12Hz-0.6B-Base-GGUF/qwen3-tts-12hz-0.6b-base-q8_0.gguf", bytes: 1991217728, sha256: "c7d0e6c9485a25ae1f6a4c0796f0023230a0051c44cbd2bd05d73770f2cce637", languages: "en zh ja ko de fr ru pt es it", license: "Apache-2.0", espeak: false, voices: &[
        Voice { id: "female-1", name: "Female 1", file: Some((339918, "f7dd6a3e1bb24b54c47aab237c88d9eb7d883c4c6ae4d3f8a1e64b1bbbc33392")), said: Some("As yet, they had been unable to attempt any fancy riding with their ponies, owing to the rugged nature of the country through which they had been journeying.") },
        Voice { id: "male-1", name: "Male 1", file: Some((403278, "aeb2b5c256c2511ee25a3d6f4a01f6a0f91bb9d31bb2f836bd49c11f69582432")), said: Some("The heavy, lumpy sea strained her cordage, her timbers creaked, and she labored painfully in the trough of the sea.") },
        Voice { id: "female-2", name: "Female 2", file: Some((443598, "5943b56b205a11fbf7118cb044554633ef915f7f823c271a2bb6cc769443ed80")), said: Some("So soon as the growth of the child had rendered him fitted for it, he had brought him out on the stage, that is, he had produced him in front of the van.") },
        Voice { id: "male-2", name: "Male 2", file: Some((391758, "0c4e4efa6120dfa1391e968e8fe63207d3499159bf8bc523aa98a259f07ab884")), said: Some("The Reverend Mr. North, in this cool atmosphere, seemed to recover himself, and conversation progressed with some sprightliness.") },
    ] },
    Model { id: "piper-lessac", name: "Piper", path: "Piper-TTS-GGUF/piper-en-us-lessac-medium-orig.gguf", bytes: 62662016, sha256: "12432fab389024e7f839fbc0d989afba46e74bf0d2fa75495642b3ae44a4b093", languages: "en", license: "MIT", espeak: true, voices: &[
        Voice { id: "lessac", name: "Lessac", file: None, said: None },
    ] },
    Model { id: "kitten-tts-mini", name: "Kitten TTS Mini", path: "KittenTTS-GGUF/kitten-tts-mini-0.8-orig.gguf", bytes: 302167648, sha256: "485a50101b6c16e98c842f231780789d54136ffb07a6cacb33dc0735103274d7", languages: "en", license: "Apache-2.0", espeak: true, voices: &[
        Voice { id: "Bella", name: "Bella", file: None, said: None },
        Voice { id: "Jasper", name: "Jasper", file: None, said: None },
        Voice { id: "Luna", name: "Luna", file: None, said: None },
        Voice { id: "Bruno", name: "Bruno", file: None, said: None },
        Voice { id: "Rosie", name: "Rosie", file: None, said: None },
        Voice { id: "Hugo", name: "Hugo", file: None, said: None },
        Voice { id: "Kiki", name: "Kiki", file: None, said: None },
        Voice { id: "Leo", name: "Leo", file: None, said: None },
    ] },
    Model { id: "pocket-tts-english", name: "Pocket TTS English", path: "PocketTTS-GGUF/english/pocket-tts-english-q8_0.gguf", bytes: 127867968, sha256: "3f71cf6a51f93c2f2e554e98970a3f49fb9a98d0c64bed5a815e65be3d2ff588", languages: "en", license: "CC BY 4.0", espeak: false, voices: &[
        Voice { id: "alba", name: "Alba", file: Some((6194424, "69c32db63ca56843d994f81f343f62e0bf2d73f7e4c9bc73e44bb1110b1d8845")), said: None },
        Voice { id: "anna", name: "Anna", file: Some((7816440, "5ea82f78db006c9fd34e32ddd5aae82674b5b32646097977436458d00af80dfa")), said: None },
        Voice { id: "eve", name: "Eve", file: Some((6538488, "ea9c2faf862a6c9d2cb61910fdf02842ae56940382cc8c1000fdb1b43269692b")), said: None },
        Voice { id: "jane", name: "Jane", file: Some((7374072, "37386227ca8ec5bf1b8e516c13d132ce5ff5437a304fe90129a1c62f41d9a008")), said: None },
        Voice { id: "charles", name: "Charles", file: Some((6194424, "299edc20182eeccfbf94e308626f259da4fbf339daa8d5905218f2b1774639b8")), said: None },
        Voice { id: "george", name: "George", file: Some((6243576, "0c1c6c57c55a98d81254b33728150c7776f40647fe95258d1a6c1a02780b5d02")), said: None },
        Voice { id: "michael", name: "Michael", file: Some((7275768, "8937f724ac4719b9aa51ea0ba1f18f9de0af7a663ad6263558266c1a53c9722d")), said: None },
        Voice { id: "paul", name: "Paul", file: Some((6980856, "ed7a019168f94dfe77009f1b0de59387abc6fbb0db954d38ce722ecb77da61aa")), said: None },
    ] },
    Model { id: "pocket-tts-french", name: "Pocket TTS Français", path: "PocketTTS-GGUF/french/pocket-tts-french-q8_0.gguf", bytes: 128117408, sha256: "ae7e6d536c20245d216a7ec9404124cf67f913380bf41a6380c55d6ca9dbaef5", languages: "fr", license: "CC BY 4.0", espeak: false, voices: &[
        Voice { id: "alba", name: "Alba", file: Some((6244152, "4c80b1438668290542068bbc9515abd2c267f4cc86764c6633fcde395d1b2681")), said: None },
        Voice { id: "anna", name: "Anna", file: Some((7620408, "7a7fae31e4b0e16102cb2514f96189cdb57c8403f5f7aba2b37aa942e2d03488")), said: None },
        Voice { id: "eve", name: "Eve", file: Some((6145848, "b642a43b786fb60571656814cc66f9c24f8a457ea9f727903ea97d647d5ceedb")), said: None },
        Voice { id: "jane", name: "Jane", file: Some((7325496, "1482685d8a1a22a7294df650f61293bab353445710e26a60ae057cbf4ad85221")), said: None },
        Voice { id: "charles", name: "Charles", file: Some((6195000, "956942f32745023f512ca99a45514648c8bbf4a4edc5bb5fdcb7c1a5dd5fbf97")), said: None },
        Voice { id: "george", name: "George", file: Some((5900088, "b7513caf686418ec303dfd87dc6ddbcc020df9bf5964cb4afcd0b72b602afa6f")), said: None },
        Voice { id: "michael", name: "Michael", file: Some((7128888, "7dc7c44c71e514fcec8203a310676c410b3a68280dd52f6d60c424d51a8b638a")), said: None },
        Voice { id: "paul", name: "Paul", file: Some((6833976, "85d2f623d5de93dbc33b56f7cbdb90bfaf100c1a7a0958848326223bc7cda5ed")), said: None },
    ] },
    Model { id: "pocket-tts-german", name: "Pocket TTS Deutsch", path: "PocketTTS-GGUF/german/pocket-tts-german-q8_0.gguf", bytes: 127868448, sha256: "d99a966c42026dbe119863ad8a8c96ddd3c8d2e800dfe2ab75a0caa579293268", languages: "de", license: "CC BY 4.0", espeak: false, voices: &[
        Voice { id: "alba", name: "Alba", file: Some((6194424, "b5a1933388634f63f0f709d3139f64d3c78281160d4a3bf6ea3bd1abc3ba94b6")), said: None },
        Voice { id: "anna", name: "Anna", file: Some((7816440, "6aa8e46421e4a8a602976918ed407fde55e7603b313acbe2e4432905b8bee7bc")), said: None },
        Voice { id: "eve", name: "Eve", file: Some((6538488, "223f60a58a28236b27ca361e01f182fb919e72f0e3dceffb3bf18f006a0d0097")), said: None },
        Voice { id: "jane", name: "Jane", file: Some((7374072, "4572c0d06ce058ecb4f54d5059dcb872b3084d0cef95958faaf73bd4e1ccaf28")), said: None },
        Voice { id: "charles", name: "Charles", file: Some((6194424, "c8bbc4a0e46cd0f16df2aaed7dfe811a0ca2d93799837ca4200851db906530b4")), said: None },
        Voice { id: "george", name: "George", file: Some((6243576, "bb0ecc9d5524fe64102f44c190be74d2dbee33bcf51f44dbb16e9b6b046496e1")), said: None },
        Voice { id: "michael", name: "Michael", file: Some((7275768, "6a491e111f277fab05bc05696691d621fd0847ae3b3be9271beb64453970d0f2")), said: None },
        Voice { id: "paul", name: "Paul", file: Some((6980856, "3f74b464af87e9f8ee59895d806d6a2a05b5e7c345491d03177a92bc66a0eede")), said: None },
    ] },
    Model { id: "pocket-tts-italian", name: "Pocket TTS Italiano", path: "PocketTTS-GGUF/italian/pocket-tts-italian-q8_0.gguf", bytes: 127868704, sha256: "aa25eb6c0d73fa90a26c07ed5453f44c321ff483b33e96e5c3693b6f76ef9149", languages: "it", license: "CC BY 4.0", espeak: false, voices: &[
        Voice { id: "alba", name: "Alba", file: Some((6194424, "7d2bd2e5df41e5ede229857bcc2b56d41856725465260c330ba847e8a945442c")), said: None },
        Voice { id: "anna", name: "Anna", file: Some((7816440, "2d1bb064780b6b3c4a77a336c51335fde6dd07b506ccf329d2d0872ad6327c5f")), said: None },
        Voice { id: "eve", name: "Eve", file: Some((6538488, "6bd49ded51178b6a388bfad57360d4f3b795f89fa7155923efbd968405f01c9f")), said: None },
        Voice { id: "jane", name: "Jane", file: Some((7374072, "56bcf13e73c2143ab431e59be4d4b67ef0cb086ce63626f290a5edcbd1c3fa7f")), said: None },
        Voice { id: "charles", name: "Charles", file: Some((6194424, "1e4b6dafd17e0bb4489590f821f7083b598bd0dbe6d93bcabc8b72bb383881d5")), said: None },
        Voice { id: "george", name: "George", file: Some((6243576, "c54fd34b252255f61f007fda923d8cb33b3f960b4806335ace0a74c2227a878d")), said: None },
        Voice { id: "michael", name: "Michael", file: Some((7275768, "3a52c4eb205affd8da5b8d8d2e384328b258f6652f2ad170311bb28f5cdab714")), said: None },
        Voice { id: "paul", name: "Paul", file: Some((6980856, "c0a1913b9bf224d61d15562c3f1ff778e6ecfb77432c998ce785b3c04a19d9a0")), said: None },
    ] },
    Model { id: "pocket-tts-portuguese", name: "Pocket TTS Português", path: "PocketTTS-GGUF/portuguese/pocket-tts-portuguese-q8_0.gguf", bytes: 127869632, sha256: "e6e76fde1770586b11fab5a7d4fa07006d911098718991e242ca6006bd0513cd", languages: "pt", license: "CC BY 4.0", espeak: false, voices: &[
        Voice { id: "alba", name: "Alba", file: Some((6194424, "855b277ffa0e1f1600acacdb72f4e8609af7db7bbb5236dd904d1472c27541d2")), said: None },
        Voice { id: "anna", name: "Anna", file: Some((7816440, "70ef78480c1d90f502826c10b0512effa34262453e22a76d5992d5fa1e8182bb")), said: None },
        Voice { id: "eve", name: "Eve", file: Some((6538488, "c3d3526bdf0d4f82a3e6cc8bca62148a20c69bbe6596fb72920478688f378488")), said: None },
        Voice { id: "jane", name: "Jane", file: Some((7374072, "de8f3516290a8f554785366cd2ce5dac1ad6abf694b6d37a41553b092eeb508e")), said: None },
        Voice { id: "charles", name: "Charles", file: Some((6194424, "e643bddfba4c1c302f0589c09a18ac553af9fa2c7e82109e12a1a89225dd06bb")), said: None },
        Voice { id: "george", name: "George", file: Some((6243576, "f727f2820a343dc8cb0f867478e8feae9ecc8da41d6a84e6e051f1c192d20bb4")), said: None },
        Voice { id: "michael", name: "Michael", file: Some((7275768, "d9348313f6e9d7badd420cffac11a59dc5767eeeccc7a679f8cfaaffecce7f2c")), said: None },
        Voice { id: "paul", name: "Paul", file: Some((6980856, "ce48b67d732704f38985b38f5d5dea54175fa5bca795379cad0cffd55e534668")), said: None },
    ] },
    Model { id: "pocket-tts-spanish", name: "Pocket TTS Español", path: "PocketTTS-GGUF/spanish/pocket-tts-spanish-q8_0.gguf", bytes: 127869504, sha256: "d2645064c191d0b9b8daf6d24d2b8a310d89f694c9b3523c1258bc9455adcaff", languages: "es", license: "CC BY 4.0", espeak: false, voices: &[
        Voice { id: "alba", name: "Alba", file: Some((6194424, "694be334ed6dda508b125e22a6ae480036d1c99923cccd92a643a348867f3235")), said: None },
        Voice { id: "anna", name: "Anna", file: Some((7816440, "fe964cdad79e8c2c0d2ca30bc9dc8479c6f38b45b77512975a6e272109367337")), said: None },
        Voice { id: "eve", name: "Eve", file: Some((6538488, "3fdb6a2ddd06f339b015ec90aea2ea004c260fe463c9526e020249b307096a41")), said: None },
        Voice { id: "jane", name: "Jane", file: Some((7374072, "1bf9bfe3172412c44d0c7227e49eeb40b060f6833e2f6f365f0bbcde757afd09")), said: None },
        Voice { id: "charles", name: "Charles", file: Some((6194424, "d620942926b0a30dcf002212221c89bb4f3b8b9b9bd2cc7d034c5e1c792a675f")), said: None },
        Voice { id: "george", name: "George", file: Some((6243576, "da140d63300c46c31b49ec26402a0b4efed5d773da8310cf4ccca115853cdc87")), said: None },
        Voice { id: "michael", name: "Michael", file: Some((7275768, "ca3dfdaff6a2bf70ef9b2ab69bc66dce6d16fb06d4d7473be92610d3e43e9e15")), said: None },
        Voice { id: "paul", name: "Paul", file: Some((6980856, "fcd677f0459352f7cdf62d7a1424a663bd49fc8921fb2b8e346ef9b45c92dd04")), said: None },
    ] },
    Model { id: "pocket-tts-small", name: "Pocket TTS Small", path: "PocketTTS-Small-GGUF/english-18m-refl/english-18m-refl-f32.gguf", bytes: 111809536, sha256: "f19bbf172c443ce63aaf22ce2d2fbabf45726cc48694c3c4904e8ec4a8661a3c", languages: "en", license: "CC BY 4.0", espeak: false, voices: &[
        Voice { id: "alba", name: "Alba", file: Some((4163992, "e1aa12e17245952e044853867deef5e77ec4474df119cbeefa4ed2a3d878a7b1")), said: None },
    ] },
];
