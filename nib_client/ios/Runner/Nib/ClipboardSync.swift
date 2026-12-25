import Foundation
import UIKit

/// Shares this device's clipboard with the computer, when the person turned that on there.
///
/// It connects to the app's own loopback port, which the link carries to the computer. The
/// computer answers with a single byte when it is sharing and closes the connection when it is
/// not, which is the usual case. Then what is copied here is sent, and what the computer sends is
/// put on the clipboard. iOS only tells the app about copies while it is in front, and asks the
/// person to allow reading what another app copied, so that is when copies are seen.
final class ClipboardSync {
  private static let retry: TimeInterval = 3

  private let lock = NSLock()
  private var running = false
  private var connection: BlockingConnection?
  private var observer: NSObjectProtocol?
  /// What was last moved either way, and the clipboard's own count after the app put something on
  /// it, so that change is not sent back.
  private var last: Clip?
  private var ownCount = -1
  private let sending = DispatchQueue(label: "dev.victorcarreras.nib.clipboard.send")

  func start() {
    lock.lock()
    if running {
      lock.unlock()
      return
    }
    running = true
    lock.unlock()
    nibThread("NibClipboard") { [self] in loop() }
  }

  func stop() {
    lock.lock()
    running = false
    let current = connection
    lock.unlock()
    current?.close()
  }

  private var isRunning: Bool {
    lock.lock()
    defer { lock.unlock() }
    return running
  }

  private func loop() {
    while isRunning {
      syncOnce()
      if !isRunning { break }
      Thread.sleep(forTimeInterval: Self.retry)
    }
  }

  private func syncOnce() {
    let link = BlockingConnection.loopback(port: ClipboardProtocol.port)
    do { try link.start(timeout: 2) } catch {
      link.close()
      return
    }
    lock.lock()
    connection = link
    lock.unlock()
    defer {
      stopWatching()
      link.close()
      lock.lock()
      connection = nil
      lock.unlock()
    }
    do {
      // Closed without a word means the computer isn't sharing its clipboard.
      guard try link.readExactly(1)[0] == ClipboardProtocol.syncing else { return }
      watch(link)
      while isRunning {
        apply(try ClipboardProtocol.decode(from: link))
      }
    } catch {
      NSLog("NibClipboard: connection ended: \(error)")
    }
  }

  private func watch(_ link: BlockingConnection) {
    DispatchQueue.main.async { [self] in
      observer = NotificationCenter.default.addObserver(
        forName: UIPasteboard.changedNotification, object: nil, queue: .main
      ) { [self] _ in copied(to: link) }
    }
  }

  private func stopWatching() {
    DispatchQueue.main.async { [self] in
      if let observer { NotificationCenter.default.removeObserver(observer) }
      observer = nil
    }
  }

  /// The clipboard changed: send it to the computer unless it is what the computer just sent.
  private func copied(to link: BlockingConnection) {
    let board = UIPasteboard.general
    guard board.changeCount != ownCount, let clip = Self.read(board), clip != last else { return }
    last = clip
    sending.async {
      do { try link.write(try ClipboardProtocol.encode(clip)) } catch {
        NSLog("NibClipboard: couldn't send the clipboard: \(error)")
        link.close()
      }
    }
  }

  private static func read(_ board: UIPasteboard) -> Clip? {
    var items: [ClipItem] = []
    var room = ClipboardProtocol.maxClip
    if let png = board.data(forPasteboardType: "public.png") ?? board.image?.pngData(),
      png.count <= room, ClipboardProtocol.isValid(mime: ClipboardProtocol.png, data: png)
    {
      items.append(ClipItem(mime: ClipboardProtocol.png, data: png))
      room -= png.count
    }
    if let text = board.string?.data(using: .utf8), text.count <= room {
      items.append(ClipItem(mime: ClipboardProtocol.text, data: text))
      room -= text.count
    }
    if let html = board.data(forPasteboardType: "public.html"), html.count <= room,
      ClipboardProtocol.isValid(mime: ClipboardProtocol.html, data: html)
    {
      items.append(ClipItem(mime: ClipboardProtocol.html, data: html))
    }
    return items.isEmpty ? nil : Clip(items: items)
  }

  /// Puts what the computer copied on this device's clipboard.
  private func apply(_ clip: Clip) {
    var item: [String: Any] = [:]
    if let png = clip.data(of: ClipboardProtocol.png) { item["public.png"] = png }
    if let text = clip.data(of: ClipboardProtocol.text), let string = String(data: text, encoding: .utf8) {
      item["public.utf8-plain-text"] = string
    }
    if let html = clip.data(of: ClipboardProtocol.html) { item["public.html"] = html }
    guard !item.isEmpty else { return }
    last = clip
    DispatchQueue.main.async { [self] in
      UIPasteboard.general.setItems([item], options: [:])
      ownCount = UIPasteboard.general.changeCount
    }
  }
}
