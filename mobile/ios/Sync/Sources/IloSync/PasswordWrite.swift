import CryptoKit
import Foundation

enum PasswordTag {
  private static let escaped: [UInt32] = [
    0xffff_ffff, 0xd400_002d, 0x7800_0000, 0xb800_0001,
    0xffff_ffff, 0xffff_ffff, 0xffff_ffff, 0xffff_ffff,
  ]

  static func escapePath(_ text: String) -> String {
    let hex = Array("0123456789ABCDEF".utf8)
    var out = Bytes()
    for byte in text.utf8 {
      if escaped[Int(byte >> 5)] & (1 << UInt32(byte & 31)) != 0 {
        out += [UInt8(ascii: "%"), hex[Int(byte >> 4)], hex[Int(byte & 15)]]
      } else {
        out.append(byte)
      }
    }
    return String(decoding: out, as: UTF8.self)
  }

  static func name(
    secret: Bytes, origin: String, usernameElement: String, username: String, passwordElement: String,
    realm: String
  ) -> String {
    let plain = [origin, usernameElement, username, passwordElement, realm].map(escapePath)
      .joined(separator: "|")
    let key = HKDF<SHA256>.deriveKey(
      inputKeyMaterial: SymmetricKey(data: secret), info: Data("ilo sync client tags v1".utf8),
      outputByteCount: 32)
    return Bytes(HMAC<SHA256>.authenticationCode(for: Bytes(plain.utf8), using: key)).base64URL
  }

  static func hash(
    secret: Bytes, origin: String, usernameElement: String, username: String, passwordElement: String,
    realm: String
  ) -> String {
    clientTagHash(
      type: DataType.passwords,
      tag: name(
        secret: secret, origin: origin, usernameElement: usernameElement, username: username,
        passwordElement: passwordElement, realm: realm))
  }

  static func hash(secret: Bytes, realm: String, username: String) -> String {
    hash(secret: secret, origin: realm, usernameElement: "", username: username, passwordElement: "", realm: realm)
  }

  static func takes(_ realm: String) -> Bool {
    for scheme in ["https://", "http://"] where realm.hasPrefix(scheme) && realm.hasSuffix("/") {
      let authority = realm.dropFirst(scheme.count).dropLast()
      let parts = authority.split(separator: ":", omittingEmptySubsequences: false)
      guard parts.count <= 2, let host = parts.first, !host.isEmpty,
        host.utf8.allSatisfy({ ($0 >= 0x61 && $0 <= 0x7a) || ($0 >= 0x30 && $0 <= 0x39) || $0 == 0x2e || $0 == 0x2d })
      else { return false }
      if parts.count == 2 {
        guard let port = Int(parts[1]), port > 0, port < 65536, String(port) == parts[1] else { return false }
      }
      return true
    }
    return false
  }
}

enum PasswordData {
  static func time(_ date: Date) -> Int64 {
    Int64(((date.timeIntervalSince1970 + 11_644_473_600) * 1_000_000).rounded())
  }

  static func new(realm: String, username: String, password: String, at now: Date) -> Bytes {
    var data = ProtoWriter()
    data.int(1, 0)
    data.string(2, realm)
    data.string(3, realm)
    data.string(4, "")
    data.string(5, "")
    data.string(6, username)
    data.string(7, "")
    data.string(8, password)
    data.int(11, time(now))
    data.bool(12, false)
    data.int(13, 0)
    data.int(14, 0)
    data.string(15, "")
    data.string(16, "")
    data.string(17, "")
    data.int(18, time(now))
    data.message(19) { _ in }
    data.int(20, time(now))
    data.message(22) { _ in }
    data.string(23, "")
    data.string(24, "")
    data.int(25, 0)
    data.bool(26, false)
    data.string(27, "")
    data.int(28, 0)
    data.bool(29, false)
    return data.bytes
  }

  static func changed(_ data: Bytes, password: String, at now: Date) -> Bytes? {
    guard let fields = protoFields(data) else { return nil }
    var out = ProtoWriter()
    for field in fields where ![8, 18, 19, 20].contains(field.number) { out.field(field) }
    out.string(8, password)
    out.int(18, time(now))
    out.int(20, time(now))
    return out.bytes
  }

  static func notes(of data: Bytes) -> Bytes {
    protoFields(data)?.last(22)?.bytes ?? []
  }
}

struct PasswordWrite: Codable, Equatable, Sendable {
  var encrypted: EncryptedData
  var notes: EncryptedData
  var base: Int64
  var saved: Int64

  init?(_ data: Bytes, keys: Keybag, base: Int64, saved: Int64) {
    guard let encrypted = keys.encrypt(data), let notes = keys.encrypt(PasswordData.notes(of: data))
    else { return nil }
    self.encrypted = encrypted
    self.notes = notes
    self.base = base
    self.saved = saved
  }
}

extension Account {
  func login(_ hash: String) -> EncryptedData? {
    state.passwordWrites?[hash]?.encrypted ?? state.passwords?[hash]?.encrypted
  }

  var hasPasswordWrites: Bool {
    state.passwordWrites?.isEmpty == false
  }

  private func savable(_ site: URL, _ password: String) -> String? {
    guard phase == .ready, keys != nil, !password.isEmpty, let realm = PasswordForm.realm(of: site),
      PasswordTag.takes(realm)
    else { return nil }
    return realm
  }

  private func unused(realm: String, username: String) -> String? {
    guard let secret = secrets.read("secret"), secret.count == RecoveryWords.secretLength else { return nil }
    let hash = PasswordTag.hash(secret: Bytes(secret), realm: realm, username: username)
    return login(hash) == nil ? hash : nil
  }

  public func saving(username: String, password: String, on site: URL) -> LoginSaving {
    guard let realm = savable(site, password) else { return .none }
    let index = index()
    if index.never.contains(realm) { return .none }
    if let known = index.logins[realm]?.first(where: { $0.username == username }) {
      guard let form = form(known.id) else { return .none }
      return form.password == password ? .none : .update
    }
    return unused(realm: realm, username: username) == nil ? .none : .save
  }

  public func save(username: String, password: String, on site: URL) throws {
    guard let keys, let realm = savable(site, password) else { throw SavedLoginError.notSaved }
    let now = Date()
    let hash: String
    let data: Bytes
    let index = index()
    if index.never.contains(realm) { throw SavedLoginError.notSaved }
    if let known = index.logins[realm]?.first(where: { $0.username == username }) {
      guard let plain = login(known.id).flatMap(keys.decrypt), let form = PasswordForm(plain) else {
        throw SavedLoginError.notSaved
      }
      if form.password == password { return }
      guard let changed = PasswordData.changed(plain, password: password, at: now) else {
        throw SavedLoginError.notSaved
      }
      hash = known.id
      data = changed
    } else {
      guard let new = unused(realm: realm, username: username) else { throw SavedLoginError.notSaved }
      hash = new
      data = PasswordData.new(realm: realm, username: username, password: password, at: now)
    }
    guard
      let write = PasswordWrite(data, keys: keys, base: state.passwords?[hash]?.version ?? 0, saved: protoTime(now))
    else { throw SavedLoginError.notSaved }
    var writes = state.passwordWrites ?? [:]
    writes[hash] = write
    state.passwordWrites = writes
    loginIndex = nil
    persist()
    requestSync()
  }

  private func drop(_ hash: String) {
    state.passwordWrites?[hash] = nil
    loginIndex = nil
  }

  private func settled(_ hash: String, _ keys: Keybag, undone: inout Bool) -> PasswordWrite? {
    guard var write = state.passwordWrites?[hash] else { return nil }
    guard let mine = keys.decrypt(write.encrypted), let form = PasswordForm(mine) else {
      drop(hash)
      undone = true
      return nil
    }
    let record = state.passwords?[hash]
    if let record, record.version != write.base {
      if record.encrypted == write.encrypted {
        drop(hash)
        return nil
      }
      guard let theirs = keys.decrypt(record.encrypted), let known = PasswordForm(theirs),
        known.realm == form.realm, known.username == form.username
      else {
        drop(hash)
        undone = true
        return nil
      }
      if known.password == form.password {
        drop(hash)
        return nil
      }
      let saved = Date(timeIntervalSince1970: Double(write.saved) / 1000)
      guard let data = PasswordData.changed(theirs, password: form.password, at: saved),
        let again = PasswordWrite(data, keys: keys, base: record.version, saved: write.saved)
      else {
        drop(hash)
        undone = true
        return nil
      }
      write = again
    } else if record == nil, write.base != 0 {
      write.base = 0
    }
    if write.encrypted.keyName != keys.defaultName {
      guard let again = PasswordWrite(mine, keys: keys, base: write.base, saved: write.saved) else { return nil }
      write = again
    }
    if write != state.passwordWrites?[hash] {
      state.passwordWrites?[hash] = write
      loginIndex = nil
    }
    return write
  }

  func commitPasswords(_ keys: Keybag, _ session: Session, _ generation: Int, last: Bool) async throws
    -> (conflicted: Bool, undone: Bool, later: Bool)
  {
    var result = (conflicted: false, undone: false, later: false)
    guard hasPasswordWrites else { return result }
    var batch: [(hash: String, write: PasswordWrite, entry: CommitEntry)] = []
    let now = protoTime()
    for hash in (state.passwordWrites ?? [:]).keys.sorted() {
      guard let write = settled(hash, keys, undone: &result.undone) else { continue }
      let record = state.passwords?[hash]
      if record != nil, record?.id == nil {
        result.later = true
        continue
      }
      var entry = CommitEntry(
        id: record?.id ?? UUID().uuidString.lowercased(), hash: hash, version: record?.version ?? 0,
        created: record?.created ?? write.saved, modified: now)
      entry.password = write
      batch.append((hash, write, entry))
    }
    if result.undone { problem = Said.passwordNotSaved }
    persist()
    guard !batch.isEmpty else { return result }
    let response = try await send(
      SyncMessage.commit(
        share: session.email, birthday: state.birthday, cacheGUID: session.cacheGUID,
        entries: batch.map(\.entry)), generation)
    guard response.entries.count == batch.count else { throw ServerFailure.unexpected }
    for (sent, answer) in zip(batch, response.entries) {
      switch answer.result {
      case .success:
        var passwords = state.passwords ?? [:]
        passwords[sent.hash] = PasswordRecord(
          version: answer.version, encrypted: sent.write.encrypted,
          id: answer.id.isEmpty ? sent.entry.id : answer.id, created: sent.entry.created)
        state.passwords = passwords
        if state.passwordWrites?[sent.hash] == sent.write {
          drop(sent.hash)
        } else {
          again = true
        }
        loginIndex = nil
      case .conflict where !last:
        result.conflicted = true
      case .invalid, .conflict:
        drop(sent.hash)
        problem = Said.passwordNotSaved
        result.undone = true
      case .overQuota, .transient, nil:
        result.later = true
      }
    }
    persist()
    return result
  }
}
