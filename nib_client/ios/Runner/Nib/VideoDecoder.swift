import CoreMedia
import Flutter
import Foundation
import VideoToolbox

/// Connects to the video port, decodes the H.264 frames that come through it with the hardware
/// decoder, and shows them in a Flutter texture. The counterpart of the `MediaCodec` code in the
/// Android `MainActivity`.
///
/// Each frame on the socket is `[length u32 BE][Annex B access unit]`.
final class VideoDecoder: NSObject, FlutterTexture {
  private let textures: FlutterTextureRegistry
  private let port: UInt16
  private let onConnected: () -> Void
  private let onDisconnected: () -> Void

  private let lock = NSLock()
  private var running = false
  private var connection: BlockingConnection?
  private var latest: CVPixelBuffer?
  private var textureId: Int64 = 0

  // Only touched by the reader thread.
  private var session: VTDecompressionSession?
  private var format: CMVideoFormatDescription?
  private var parameters: (sps: Data, pps: Data)?
  private var frameNumber: Int64 = 0

  init(
    textures: FlutterTextureRegistry, port: UInt16, onConnected: @escaping () -> Void,
    onDisconnected: @escaping () -> Void
  ) {
    self.textures = textures
    self.port = port
    self.onConnected = onConnected
    self.onDisconnected = onDisconnected
  }

  /// Registers the texture and starts reading. Call on the main thread.
  func start() -> Int64 {
    textureId = textures.register(self)
    lock.lock()
    running = true
    lock.unlock()
    nibThread("NibDecoder") { [self] in loop() }
    return textureId
  }

  /// Stops reading and releases the texture. Call on the main thread.
  func stop() {
    lock.lock()
    running = false
    let current = connection
    lock.unlock()
    current?.close()
    textures.unregisterTexture(textureId)
    lock.lock()
    latest = nil
    lock.unlock()
  }

  private var isRunning: Bool {
    lock.lock()
    defer { lock.unlock() }
    return running
  }

  func copyPixelBuffer() -> Unmanaged<CVPixelBuffer>? {
    lock.lock()
    defer { lock.unlock() }
    return latest.map { Unmanaged.passRetained($0) }
  }

  // MARK: Reading

  /// Connects (and reconnects, a second after a loss) for as long as the decoder runs.
  private func loop() {
    while isRunning {
      let link = BlockingConnection.loopback(port: port)
      do {
        try link.start(timeout: 3)
      } catch {
        link.close()
        Thread.sleep(forTimeInterval: 1)
        continue
      }
      lock.lock()
      connection = link
      lock.unlock()
      var receivedFirstFrame = false
      do {
        while isRunning {
          let head = [UInt8](try link.readExactly(4))
          let length = Int(UInt32(head[0]) << 24 | UInt32(head[1]) << 16 | UInt32(head[2]) << 8 | UInt32(head[3]))
          guard length > 0, length <= 10 * 1024 * 1024 else {
            throw LinkError("invalid frame length \(length)")
          }
          let frame = try link.readExactly(length)
          if !receivedFirstFrame {
            receivedFirstFrame = true
            DispatchQueue.main.async(execute: onConnected)
          }
          decode(frame)
        }
      } catch {
        NSLog("NibDecoder: stream ended: \(error)")
      }
      link.close()
      lock.lock()
      connection = nil
      lock.unlock()
      endSession()
      DispatchQueue.main.async(execute: onDisconnected)
      Thread.sleep(forTimeInterval: 1)
    }
    endSession()
  }

  // MARK: Decoding

  private func decode(_ frame: Data) {
    var pictures: [Data] = []
    var sps: Data?
    var pps: Data?
    for unit in AnnexB.nalUnits(frame) {
      switch AnnexB.type(of: unit) {
      case 7: sps = unit
      case 8: pps = unit
      case 1, 5: pictures.append(unit)
      default: break
      }
    }
    if let sps, let pps, parameters?.sps != sps || parameters?.pps != pps {
      makeSession(sps: sps, pps: pps)
    }
    guard let session, let format, !pictures.isEmpty else { return }

    let payload = AnnexB.lengthPrefixed(pictures)
    var block: CMBlockBuffer?
    guard
      CMBlockBufferCreateWithMemoryBlock(
        allocator: nil, memoryBlock: nil, blockLength: payload.count, blockAllocator: nil,
        customBlockSource: nil, offsetToData: 0, dataLength: payload.count, flags: 0,
        blockBufferOut: &block) == noErr, let block
    else { return }
    let copied = payload.withUnsafeBytes {
      CMBlockBufferReplaceDataBytes(
        with: $0.baseAddress!, blockBuffer: block, offsetIntoDestination: 0, dataLength: payload.count)
    }
    guard copied == noErr else { return }

    frameNumber += 1
    var timing = CMSampleTimingInfo(
      duration: .invalid, presentationTimeStamp: CMTime(value: frameNumber, timescale: 1000),
      decodeTimeStamp: .invalid)
    var size = payload.count
    var sample: CMSampleBuffer?
    guard
      CMSampleBufferCreateReady(
        allocator: nil, dataBuffer: block, formatDescription: format, sampleCount: 1,
        sampleTimingEntryCount: 1, sampleTimingArray: &timing, sampleSizeEntryCount: 1,
        sampleSizeArray: &size, sampleBufferOut: &sample) == noErr, let sample
    else { return }

    let status = VTDecompressionSessionDecodeFrame(
      session, sampleBuffer: sample,
      flags: [._EnableAsynchronousDecompression, ._1xRealTimePlayback], infoFlagsOut: nil
    ) { [weak self] status, _, image, _, _ in
      guard status == noErr, let image else { return }
      self?.show(image)
    }
    if status == kVTInvalidSessionErr || status == kVTVideoDecoderMalfunctionErr {
      // The system took the decoder away (the app was in the background). The next frame that
      // carries the parameter sets builds a new one.
      endSession()
    }
  }

  private func makeSession(sps: Data, pps: Data) {
    endSession()
    var newFormat: CMVideoFormatDescription?
    let status = sps.withUnsafeBytes { spsBytes in
      pps.withUnsafeBytes { ppsBytes in
        let pointers = [
          spsBytes.bindMemory(to: UInt8.self).baseAddress!,
          ppsBytes.bindMemory(to: UInt8.self).baseAddress!,
        ]
        let sizes = [sps.count, pps.count]
        return CMVideoFormatDescriptionCreateFromH264ParameterSets(
          allocator: nil, parameterSetCount: 2, parameterSetPointers: pointers,
          parameterSetSizes: sizes, nalUnitHeaderLength: 4, formatDescriptionOut: &newFormat)
      }
    }
    guard status == noErr, let newFormat else { return }
    let attributes: [CFString: Any] = [
      kCVPixelBufferPixelFormatTypeKey: kCVPixelFormatType_32BGRA,
      kCVPixelBufferIOSurfacePropertiesKey: [:] as [String: Any],
      kCVPixelBufferMetalCompatibilityKey: true,
    ]
    var newSession: VTDecompressionSession?
    guard
      VTDecompressionSessionCreate(
        allocator: nil, formatDescription: newFormat, decoderSpecification: nil,
        imageBufferAttributes: attributes as CFDictionary, outputCallback: nil,
        decompressionSessionOut: &newSession) == noErr, let newSession
    else { return }
    VTSessionSetProperty(newSession, key: kVTDecompressionPropertyKey_RealTime, value: kCFBooleanTrue)
    session = newSession
    format = newFormat
    parameters = (sps, pps)
  }

  private func endSession() {
    if let session {
      VTDecompressionSessionWaitForAsynchronousFrames(session)
      VTDecompressionSessionInvalidate(session)
    }
    session = nil
    format = nil
    parameters = nil
  }

  /// Keeps the newest picture for Flutter to take. An older one that was never shown is dropped,
  /// which is what a live screen wants.
  private func show(_ image: CVPixelBuffer) {
    lock.lock()
    latest = image
    let id = textureId
    let live = running
    lock.unlock()
    guard live else { return }
    DispatchQueue.main.async { [textures] in textures.textureFrameAvailable(id) }
  }
}
