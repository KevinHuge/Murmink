import Foundation
import Speech
import AVFAudio

// Same length-prefixed PCM transport as the ONNX process. Only installed locales.
func send(_ obj:[String:Any]) {
    let bytes = try! JSONSerialization.data(withJSONObject: obj)
    FileHandle.standardOutput.write(bytes + Data([10]))
}
func readBlock(_ n:Int) -> Data? {
    var data = Data()
    while data.count < n {
        guard let part = try? FileHandle.standardInput.read(upToCount:n-data.count), !part.isEmpty else {return nil}
        data.append(part)
    }
    return data
}
@available(macOS 26, *)
func run() async throws {
    let identifier = CommandLine.arguments.dropFirst().first ?? ""
    let requested = identifier.isEmpty ? Locale.current : Locale(identifier: identifier)
    guard SpeechTranscriber.isAvailable,
          let locale = await SpeechTranscriber.supportedLocale(equivalentTo:requested),
          await SpeechTranscriber.installedLocales.contains(locale) else {
        send(["error":"Apple Speech: install language resources or select another recognizer."]); return
    }
    send(["ready":true])
    while let head = readBlock(4) {
        let count = head.withUnsafeBytes { Int($0.loadUnaligned(as: UInt32.self).littleEndian) }
        guard count > 0, count <= 32000 * 300, count % 2 == 0, let bytes=readBlock(count) else {return}
        let start=ProcessInfo.processInfo.systemUptime
        let module=SpeechTranscriber(locale:locale,preset:.transcription)
        let analyzer=SpeechAnalyzer(modules:[module])
        let frames=AVAudioFrameCount(count/2)
        let format=AVAudioFormat(commonFormat:.pcmFormatInt16,sampleRate:16000,channels:1,interleaved:false)!
        guard let buffer=AVAudioPCMBuffer(pcmFormat:format,frameCapacity:frames) else {return}
        buffer.frameLength=frames
        bytes.copyBytes(to:UnsafeMutableRawBufferPointer(start:buffer.int16ChannelData![0],count:count))
        let stream=AsyncStream<AnalyzerInput> { c in
            c.yield(AnalyzerInput(buffer:buffer)); c.finish()
        }
        let result=Task { () throws -> String in
            var s=""
            for try await part in module.results where part.isFinal { s += String(part.text.characters) }
            return s
        }
        _ = try await analyzer.analyzeSequence(stream)
        try await analyzer.finalizeAndFinishThroughEndOfInput()
        send(["text":try await result.value, "ms":Int((ProcessInfo.processInfo.systemUptime-start)*1000)])
    }
}
if #available(macOS 26, *) {
    do { try await run() } catch { send(["error":error.localizedDescription]) }
} else {
    send(["error":"Requires macOS 26+"])
}
