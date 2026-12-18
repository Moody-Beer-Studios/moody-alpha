// Assembles Moody's showcase video from the frames and the sound that the ignored
// `showcase` test writes (see crates/moody-ui/tests/it/showcase.rs), with AVFoundation only.
//
//   cargo test --release -p moody-ui --test it showcase -- --ignored --nocapture
//   swift tools/showcase/assemble.swift                 # frames + WAV -> moody-showcase.mp4
//   swift tools/showcase/assemble.swift --info          # duration, tracks, size
//   swift tools/showcase/assemble.swift --frame-at 12.5 out.png   # a frame back out
//
// Everything is read from and written to target/showcase/ of the repository this file is in.

import AVFoundation
import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

let root = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
let dir = root.appendingPathComponent("target/showcase")
let framesDir = dir.appendingPathComponent("frames")
let wavURL = dir.appendingPathComponent("moody-showcase.wav")
let movieURL = dir.appendingPathComponent("moody-showcase.mp4")
let fps: Int32 = 30

func fail(_ message: String) -> Never {
    FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
    exit(1)
}

func loadImage(_ url: URL) -> CGImage {
    guard let source = CGImageSourceCreateWithURL(url as CFURL, nil),
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil)
    else { fail("cannot read \(url.path)") }
    return image
}

func assemble(wav: AVURLAsset, wavTrack: AVAssetTrack) {
    let frames = (try? FileManager.default.contentsOfDirectory(atPath: framesDir.path))?
        .filter { $0.hasPrefix("f") && $0.hasSuffix(".png") }
        .sorted() ?? []
    if frames.isEmpty { fail("no frames in \(framesDir.path): run the showcase test first") }
    let first = loadImage(framesDir.appendingPathComponent(frames[0]))
    let (width, height) = (first.width, first.height)
    print("\(frames.count) frames of \(width) × \(height), \(Double(frames.count) / Double(fps)) s")

    try? FileManager.default.removeItem(at: movieURL)
    guard let writer = try? AVAssetWriter(outputURL: movieURL, fileType: .mp4) else { fail("cannot write \(movieURL.path)") }
    let video = AVAssetWriterInput(mediaType: .video, outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.h264,
        AVVideoWidthKey: width,
        AVVideoHeightKey: height,
        AVVideoCompressionPropertiesKey: [
            AVVideoAverageBitRateKey: 3_400_000,
            AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel,
            AVVideoMaxKeyFrameIntervalKey: 60,
        ] as [String: Any],
    ])
    video.expectsMediaDataInRealTime = false
    let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: video, sourcePixelBufferAttributes: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
        kCVPixelBufferWidthKey as String: width,
        kCVPixelBufferHeightKey as String: height,
    ])
    writer.add(video)

    // The sound, decoded from the WAV and encoded again as AAC.
    guard let reader = try? AVAssetReader(asset: wav) else { fail("cannot read \(wavURL.path)") }
    let pcm = AVAssetReaderTrackOutput(track: wavTrack, outputSettings: [
        AVFormatIDKey: kAudioFormatLinearPCM,
        AVLinearPCMBitDepthKey: 16,
        AVLinearPCMIsFloatKey: false,
        AVLinearPCMIsBigEndianKey: false,
        AVLinearPCMIsNonInterleaved: false,
    ])
    reader.add(pcm)
    let audio = AVAssetWriterInput(mediaType: .audio, outputSettings: [
        AVFormatIDKey: kAudioFormatMPEG4AAC,
        AVSampleRateKey: 48_000,
        AVNumberOfChannelsKey: 2,
        AVEncoderBitRateKey: 192_000,
    ])
    audio.expectsMediaDataInRealTime = false
    writer.add(audio)

    guard writer.startWriting(), reader.startReading() else { fail("cannot start: \(String(describing: writer.error))") }
    writer.startSession(atSourceTime: .zero)
    let group = DispatchGroup()

    group.enter()
    var next = 0
    video.requestMediaDataWhenReady(on: DispatchQueue(label: "video")) {
        while video.isReadyForMoreMediaData && next < frames.count {
            let image = loadImage(framesDir.appendingPathComponent(frames[next]))
            guard let pool = adaptor.pixelBufferPool else { fail("no pixel buffer pool: \(String(describing: writer.error))") }
            var buffer: CVPixelBuffer?
            CVPixelBufferPoolCreatePixelBuffer(nil, pool, &buffer)
            guard let buffer else { fail("no pixel buffer") }
            CVPixelBufferLockBaseAddress(buffer, [])
            let context = CGContext(
                data: CVPixelBufferGetBaseAddress(buffer),
                width: width, height: height, bitsPerComponent: 8,
                bytesPerRow: CVPixelBufferGetBytesPerRow(buffer),
                space: CGColorSpace(name: CGColorSpace.sRGB)!,
                bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue)!
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            CVPixelBufferUnlockBaseAddress(buffer, [])
            if !adaptor.append(buffer, withPresentationTime: CMTime(value: CMTimeValue(next), timescale: fps)) {
                fail("frame \(next): \(String(describing: writer.error))")
            }
            next += 1
            if next % 600 == 0 { print("  \(next) frames") }
        }
        if next >= frames.count {
            video.markAsFinished()
            group.leave()
        }
    }

    group.enter()
    var audioDone = false
    audio.requestMediaDataWhenReady(on: DispatchQueue(label: "audio")) {
        while audio.isReadyForMoreMediaData && !audioDone {
            if let sample = pcm.copyNextSampleBuffer() {
                if !audio.append(sample) { fail("audio: \(String(describing: writer.error))") }
            } else {
                audioDone = true
                audio.markAsFinished()
                group.leave()
            }
        }
    }

    group.wait()
    let finished = DispatchSemaphore(value: 0)
    writer.finishWriting { finished.signal() }
    finished.wait()
    if writer.status != .completed { fail("writing failed: \(String(describing: writer.error))") }
    print("wrote \(movieURL.path)")
}

func info() async {
    let asset = AVURLAsset(url: movieURL)
    guard let (duration, tracks) = try? await asset.load(.duration, .tracks) else { fail("cannot read \(movieURL.path)") }
    print(String(format: "duration %.3f s", CMTimeGetSeconds(duration)))
    for track in tracks {
        guard let (size, formats, range, rate, data) =
            try? await track.load(.naturalSize, .formatDescriptions, .timeRange, .nominalFrameRate, .estimatedDataRate)
        else { continue }
        let kind = track.mediaType == .video ? "video" : track.mediaType == .audio ? "audio" : track.mediaType.rawValue
        let codec = formats.first.map { CMFormatDescriptionGetMediaSubType($0) } ?? 0
        let fourcc = String(bytes: [24, 16, 8, 0].map { UInt8((codec >> $0) & 0xff) }, encoding: .ascii) ?? "?"
        let shape = track.mediaType == .video ? String(format: " %.0f × %.0f, %.2f fps,", size.width, size.height, rate) : ","
        print(String(format: "  %@ %@ %.3f s%@ %.0f kbit/s", kind, fourcc, CMTimeGetSeconds(range.duration), shape, data / 1000))
    }
    let bytes = (try? FileManager.default.attributesOfItem(atPath: movieURL.path)[.size] as? Int) ?? 0
    print(String(format: "  %.1f MB", Double(bytes) / 1_000_000))
}

func frame(at seconds: Double, to path: String) {
    let generator = AVAssetImageGenerator(asset: AVURLAsset(url: movieURL))
    generator.requestedTimeToleranceBefore = .zero
    generator.requestedTimeToleranceAfter = .zero
    var actual = CMTime.zero
    guard let image = try? generator.copyCGImage(at: CMTime(seconds: seconds, preferredTimescale: 600), actualTime: &actual) else {
        fail("no frame at \(seconds) s")
    }
    let url = URL(fileURLWithPath: path)
    guard let destination = CGImageDestinationCreateWithURL(url as CFURL, UTType.png.identifier as CFString, 1, nil) else {
        fail("cannot write \(path)")
    }
    CGImageDestinationAddImage(destination, image, nil)
    CGImageDestinationFinalize(destination)
    print(String(format: "frame at %.3f s (asked %.3f) -> %@", CMTimeGetSeconds(actual), seconds, path))
}

let args = Array(CommandLine.arguments.dropFirst())
switch args.first {
case nil:
    let wav = AVURLAsset(url: wavURL)
    guard let wavTrack = try? await wav.loadTracks(withMediaType: .audio).first else { fail("no audio in \(wavURL.path)") }
    assemble(wav: wav, wavTrack: wavTrack)
    await info()
case "--info":
    await info()
case "--frame-at":
    guard args.count == 3, let seconds = Double(args[1]) else { fail("--frame-at <seconds> <out.png>") }
    frame(at: seconds, to: args[2])
default:
    fail("usage: assemble.swift [--info | --frame-at <seconds> <out.png>]")
}
