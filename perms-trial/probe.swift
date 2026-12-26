import Foundation
import Speech
import CoreAudio
import AVFoundation

// Probe the recognizer, and with `install` fetch the on-device model dictation uses.
func report(_ tag: String) {
    let r = SFSpeechRecognizer()
    print("\(tag): locale=\(r?.locale.identifier ?? "nil") available=\(r?.isAvailable ?? false) onDevice=\(r?.supportsOnDeviceRecognition ?? false) status=\(SFSpeechRecognizer.authorizationStatus().rawValue)")
}
report("before")
if CommandLine.arguments.contains("install"), #available(macOS 26.0, *) {
    let locale = Locale(identifier: "en-US")
    let module = DictationTranscriber(locale: locale, preset: .progressiveLongDictation)
    print("dictation installed:", await DictationTranscriber.installedLocales.map(\.identifier))
    print("status:", await AssetInventory.status(forModules: [module]))
    do {
        if let request = try await AssetInventory.assetInstallationRequest(supporting: [module]) {
            print("downloading")
            try await request.downloadAndInstall()
            print("installed")
        } else { print("nothing to install") }
    } catch { print("asset error:", error) }
    print("dictation installed:", await DictationTranscriber.installedLocales.map(\.identifier))
}
report("after")
