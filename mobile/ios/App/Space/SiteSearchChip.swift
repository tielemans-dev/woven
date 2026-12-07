import IloSync
import SwiftUI

extension Browser {
  var siteSearches: [SiteSearch] {
    var mine = settings.favourites.compactMap { $0.url.host() }
    if let space = currentSpace {
      mine += (account.allPinned(in: space.id) + today(in: space.id)).compactMap { $0.url?.host() }
    }
    return SiteSearch.ordered(SiteSearch.builtIn, mine: mine)
  }

  func searches(on site: SiteSearch, matching typed: String, limit: Int = 4) -> [String] {
    guard let space = currentSpace else { return [] }
    let typed = typed.trimmingCharacters(in: .whitespaces).lowercased()
    var seen: Set<String> = []
    return (today(in: space.id) + account.allPinned(in: space.id))
      .compactMap { site.query(of: $0.url) }
      .filter { query in
        let lower = query.lowercased()
        return lower != typed && (typed.isEmpty || lower.contains(typed)) && seen.insert(lower).inserted
      }
      .prefix(limit)
      .map { $0 }
  }
}

extension SiteSearch {
  var home: URL? {
    URL(string: "https://" + host)
  }
}

struct SiteSearchChip: View {
  let site: SiteSearch

  @Environment(\.palette) private var palette

  var body: some View {
    HStack(spacing: 6) {
      SiteIcon(url: site.home, label: site.name, size: 16)
      Text(site.name)
        .scaled(15, .semibold, relativeTo: .subheadline)
        .lineLimit(1)
    }
    .foregroundStyle(palette.text)
    .padding(.leading, 5)
    .padding(.trailing, 9)
    .frame(height: 30)
    .background(palette.plate, in: .rect(cornerRadius: 10, style: .continuous))
    .fixedSize()
    .accessibilityElement(children: .ignore)
    .accessibilityLabel("Searching \(site.name)")
  }
}
