import Foundation

nonisolated struct SiteSearch: Hashable, Identifiable, Sendable {
  var name: String
  var host: String
  var template: String

  var id: String { host }

  private static let terms = "{searchTerms}"

  private static func plain(_ typed: String) -> String {
    typed.replacingOccurrences(of: "\u{00A0}", with: " ")
  }

  func search(_ query: String) -> URL? {
    var allowed = CharacterSet.alphanumerics
    allowed.insert(charactersIn: "-._~")
    let encoded = Self.plain(query).trimmingCharacters(in: .whitespaces).addingPercentEncoding(withAllowedCharacters: allowed) ?? ""
    return URL(string: template.replacingOccurrences(of: Self.terms, with: encoded))
  }

  func query(of url: URL?) -> String? {
    let mark = "iloq0"
    guard let url, let host = url.host(), let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
      let shape = URLComponents(string: template.replacingOccurrences(of: Self.terms, with: mark)), let shapeHost = shape.host,
      Site.registrableDomain(of: host) == Site.registrableDomain(of: shapeHost)
    else { return nil }
    func tail(_ whole: String?, after pattern: String?) -> String? {
      guard let whole, let pattern, let cut = pattern.range(of: mark), whole.hasPrefix(pattern[..<cut.lowerBound]) else { return nil }
      return String(whole.dropFirst(pattern[..<cut.lowerBound].count).prefix { $0 != "/" })
    }
    func bare(_ path: String) -> String { path.hasSuffix("/") ? String(path.dropLast()) : path }
    let found: String? =
      if let item = shape.queryItems?.first(where: { $0.value == mark }) {
        bare(parts.path) == bare(shape.path) ? parts.queryItems?.first { $0.name == item.name }?.value : nil
      } else {
        tail(parts.path, after: shape.path) ?? tail(parts.fragment, after: shape.fragment)
      }
    let query = found?.replacingOccurrences(of: "+", with: " ").trimmingCharacters(in: .whitespaces)
    return query.flatMap { $0.isEmpty ? nil : $0 }
  }

  static func entered(_ text: String, after before: String, among sites: [SiteSearch]) -> SiteSearch? {
    let text = plain(text), before = plain(before)
    guard before.hasSuffix(" "), text == before.dropLast() + ". " || text == before + " " else { return nil }
    let word = before.dropLast().lowercased()
    guard !word.isEmpty, word.first?.isWhitespace == false, word.last?.isWhitespace == false else { return nil }
    if let exact = sites.first(where: { $0.name.lowercased() == word || $0.host == word }) { return exact }
    guard word.count >= 2 else { return nil }
    return sites.first { site in
      let name = site.name.lowercased()
      return name.hasPrefix(word) || name.replacingOccurrences(of: " ", with: "").hasPrefix(word) || site.host.hasPrefix(word)
        || name.split(separator: " ").dropFirst().contains { $0.hasPrefix(word) }
    }
  }

  static func query(in text: String, after name: String) -> String? {
    text.hasPrefix(name) ? String(text.dropFirst(name.count)) : nil
  }

  static func left(of name: String, as text: String) -> String {
    text == name.dropLast() ? String(name.dropLast(2)) : text
  }

  static func ordered(_ known: [SiteSearch], mine: [String]) -> [SiteSearch] {
    let mine = Set(mine.map(Site.registrableDomain))
    let own = known.filter { mine.contains(Site.registrableDomain(of: $0.host)) }
    return own + known.filter { !own.contains($0) }
  }

  static let builtIn: [SiteSearch] = [
    SiteSearch(name: "Google Drive", host: "drive.google.com", template: "https://drive.google.com/drive/search?q={searchTerms}"),
    SiteSearch(name: "Gmail", host: "mail.google.com", template: "https://mail.google.com/mail/u/0/#search/{searchTerms}"),
    SiteSearch(name: "Google Maps", host: "maps.google.com", template: "https://www.google.com/maps/search/{searchTerms}"),
    SiteSearch(name: "Google Calendar", host: "calendar.google.com", template: "https://calendar.google.com/calendar/r/search?q={searchTerms}"),
    SiteSearch(name: "Google Docs", host: "docs.google.com", template: "https://docs.google.com/document/u/0/?q={searchTerms}"),
    SiteSearch(name: "Dropbox", host: "dropbox.com", template: "https://www.dropbox.com/search/personal?query={searchTerms}"),
    SiteSearch(name: "Amazon", host: "amazon.com", template: "https://www.amazon.com/s?k={searchTerms}"),
    SiteSearch(name: "GitHub", host: "github.com", template: "https://github.com/search?q={searchTerms}"),
    SiteSearch(name: "Figma", host: "figma.com", template: "https://www.figma.com/files/search?q={searchTerms}"),
    SiteSearch(name: "X", host: "x.com", template: "https://x.com/search?q={searchTerms}"),
    SiteSearch(name: "X", host: "twitter.com", template: "https://x.com/search?q={searchTerms}"),
    SiteSearch(name: "YouTube", host: "youtube.com", template: "https://www.youtube.com/results?search_query={searchTerms}"),
    SiteSearch(name: "Wikipedia", host: "wikipedia.org", template: "https://en.wikipedia.org/wiki/Special:Search?search={searchTerms}"),
    SiteSearch(name: "Reddit", host: "reddit.com", template: "https://www.reddit.com/search/?q={searchTerms}"),
    SiteSearch(name: "SoundCloud", host: "soundcloud.com", template: "https://soundcloud.com/search?q={searchTerms}"),
    SiteSearch(name: "Asana", host: "asana.com", template: "https://app.asana.com/0/search?q={searchTerms}"),
    SiteSearch(name: "LinkedIn", host: "linkedin.com", template: "https://www.linkedin.com/search/results/all/?keywords={searchTerms}"),
    SiteSearch(name: "Apple Music", host: "music.apple.com", template: "https://music.apple.com/search?term={searchTerms}"),
    SiteSearch(name: "Spotify", host: "spotify.com", template: "https://open.spotify.com/search/{searchTerms}"),
  ]
}
