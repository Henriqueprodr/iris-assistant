// stt-helper <file.wav> [locale] [custom words, comma separated]
// Transcribes a recording on this Mac and prints the text.
// macOS 26+: SpeechAnalyzer/SpeechTranscriber (on-device, works with Siri and Dictation off).
// Older Macs, or if that fails: SFSpeechRecognizer (needs Dictation on).
// Exit 2 = not allowed, 3 = unavailable, 4 = Dictation is off.
import AVFoundation
import Foundation
import Speech

let args = CommandLine.arguments
guard args.count >= 2 else {
    FileHandle.standardError.write("usage: stt-helper <file.wav> [locale] [words]\n".data(using: .utf8)!)
    exit(64)
}
let url = URL(fileURLWithPath: args[1])
let localeId = args.count > 2 && !args[2].isEmpty ? args[2] : Locale.current.identifier
let words = args.count > 3 ? args[3].split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) } : []

func fail(_ msg: String, _ code: Int32) -> Never {
    FileHandle.standardError.write((msg + "\n").data(using: .utf8)!)
    exit(code)
}

@available(macOS 26.0, *)
func analyzerTranscribe() async throws -> String? {
    guard let locale = await SpeechTranscriber.supportedLocale(equivalentTo: Locale(identifier: localeId)) else { return nil }
    let transcriber = SpeechTranscriber(locale: locale, transcriptionOptions: [], reportingOptions: [], attributeOptions: [])
    // the speech model is downloaded once, the first time a language is used
    if let install = try await AssetInventory.assetInstallationRequest(supporting: [transcriber]) {
        try await install.downloadAndInstall()
    }
    let analyzer = SpeechAnalyzer(modules: [transcriber])
    if !words.isEmpty {
        let context = AnalysisContext()
        context.contextualStrings[.general] = words
        try await analyzer.setContext(context)
    }
    let file = try AVAudioFile(forReading: url)
    let collect = Task { () -> String in
        var s = ""
        for try await r in transcriber.results { s += String(r.text.characters) }
        return s
    }
    if let last = try await analyzer.analyzeSequence(from: file) {
        try await analyzer.finalizeAndFinish(through: last)
    } else {
        await analyzer.cancelAndFinishNow()
    }
    return try await collect.value.trimmingCharacters(in: .whitespacesAndNewlines)
}

if #available(macOS 26.0, *) {
    var result: String?? = nil
    let sem = DispatchSemaphore(value: 0)
    Task.detached {
        result = try? await analyzerTranscribe()
        sem.signal()
    }
    sem.wait()
    if let r = result, let text = r {
        print(text)
        exit(0)
    }
}

var done = false
var status = SFSpeechRecognizer.authorizationStatus()
if status == .notDetermined {
    SFSpeechRecognizer.requestAuthorization { s in status = s; done = true }
    while !done { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
}
guard status == .authorized else { fail("Speech recognition not allowed", 2) }

guard let recognizer = SFSpeechRecognizer(locale: Locale(identifier: localeId)) ?? SFSpeechRecognizer(), recognizer.isAvailable else {
    fail("Speech recognition unavailable for \(localeId)", 3)
}
let request = SFSpeechURLRecognitionRequest(url: url)
request.shouldReportPartialResults = false
if recognizer.supportsOnDeviceRecognition { request.requiresOnDeviceRecognition = true }
if !words.isEmpty { request.contextualStrings = words }
request.addsPunctuation = true

var text = ""
var errorText: String? = nil
done = false
recognizer.recognitionTask(with: request) { result, error in
    if let r = result, r.isFinal { text = r.bestTranscription.formattedString; done = true }
    if let e = error { errorText = e.localizedDescription; done = true }
}
let deadline = Date().addingTimeInterval(60)
while !done && Date() < deadline { RunLoop.main.run(until: Date().addingTimeInterval(0.05)) }
if text.isEmpty, let e = errorText {
    if e.contains("Siri and Dictation are disabled") { fail(e, 4) }
    fail(e, 1)
}
print(text)
exit(0)
