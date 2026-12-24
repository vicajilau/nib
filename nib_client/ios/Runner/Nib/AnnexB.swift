import Foundation

/// Helpers for H.264 in the "Annex B" form the host sends: NAL units separated by start codes.
enum AnnexB {
  /// The NAL units of `data`, without their start codes (and without the zero bytes that may pad
  /// the end of one).
  static func nalUnits(_ data: Data) -> [Data] {
    let bytes = [UInt8](data)
    var starts: [(code: Int, payload: Int)] = []
    var i = 0
    while i + 2 < bytes.count {
      if bytes[i] == 0 && bytes[i + 1] == 0 && bytes[i + 2] == 1 {
        starts.append((i, i + 3))
        i += 3
      } else {
        i += 1
      }
    }
    var units: [Data] = []
    for (n, start) in starts.enumerated() {
      var end = n + 1 < starts.count ? starts[n + 1].code : bytes.count
      while end > start.payload && bytes[end - 1] == 0 { end -= 1 }
      if end > start.payload { units.append(Data(bytes[start.payload..<end])) }
    }
    return units
  }

  /// A NAL unit's type: 1 and 5 are pictures, 7 the sequence parameters, 8 the picture ones.
  static func type(of unit: Data) -> UInt8 {
    (unit.first ?? 0) & 0x1F
  }

  /// The units as the "AVCC" form the decoder wants: each preceded by its length in four bytes.
  static func lengthPrefixed(_ units: [Data]) -> Data {
    var out = Data()
    for unit in units {
      withUnsafeBytes(of: UInt32(unit.count).bigEndian) { out.append(contentsOf: $0) }
      out.append(unit)
    }
    return out
  }
}
