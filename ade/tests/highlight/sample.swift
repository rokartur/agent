import SwiftUI

/// A card.
@MainActor
public struct Card<Content: View>: View where Content: Sendable {
    @State private var isOpen = false
    @Binding var title: String
    let count: Int?
    static let limit = 0xFF_00, ratio = 1.5e-3

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Hello \(title.uppercased()), \(count ?? 0)\n")
                .font(.system(size: 13, weight: .bold))
            if isOpen { content() } // the body
        }
        .onTapGesture { withAnimation { isOpen.toggle() } }
    }

    func load(from url: URL, _ retries: Int = 3) async throws -> [String: Any] {
        guard let (data, _) = try? await URLSession.shared.data(from: url), !data.isEmpty else {
            throw Failure.missing(url)
        }
        #if os(macOS)
        print(#function, data as NSData)
        #endif
        return try JSONSerialization.jsonObject(with: data) as! [String: Any]
    }
}

enum Failure: Error { case missing(URL), other(code: Int) }

extension Array where Element == Int {
    mutating func double() { self = map { $0 * 2 } }
}
let text = """
    many "lines"
    """
switch value { case 1...5: break; case let x where x > 3: fallthrough; default: nil }
