// look-helper: reads what's in the windows on screen through Accessibility, all of it,
// including what's scrolled out of view, and scrolls a view a page at a time.
//   look-helper context --exclude-pid P --shots JSON [--budget N]   the top windows on screen
//   look-helper read --app NAME --shots JSON [--budget N]           every window of one app
//   look-helper scroll --x X --y Y [--dry 1]                         one page down under that point (dry: just find the view)
//   look-helper restore TOKEN                                        put a scrolled view back
//   look-helper trust                                                asks macOS for Accessibility if needed
//   look-helper ocr PATH [--pages N]                                 text in an image or PDF (Apple Vision; no Accessibility)
//   look-helper find JSON                                            Spotlight search of names and contents, ranked, with snippets
//   look-helper text PATH [--pages N] [--max N]                      plain text of a PDF, Word/RTF, HTML, email or text file
// Prints JSON. Exit 2 = Accessibility isn't allowed.
import AppKit
import ApplicationServices
import PDFKit
import Vision

@_silgen_name("_AXUIElementGetWindow")
func _AXUIElementGetWindow(_ element: AXUIElement, _ id: UnsafeMutablePointer<CGWindowID>) -> AXError

struct ShotGeo: Decodable {
    let index: Int
    let x: Double, y: Double, w: Double, h: Double
    let iw: Double, ih: Double
}

// ---------------------------------------------------------------- arguments

let argv = CommandLine.arguments
var opts: [String: String] = [:]
var positional: [String] = []
do {
    var i = 2
    while i < argv.count {
        if argv[i].hasPrefix("--"), i + 1 < argv.count {
            opts[String(argv[i].dropFirst(2))] = argv[i + 1]
            i += 2
        } else {
            positional.append(argv[i])
            i += 1
        }
    }
}
let shots: [ShotGeo] = (opts["shots"]?.data(using: .utf8)).flatMap { try? JSONDecoder().decode([ShotGeo].self, from: $0) } ?? []

func emit(_ v: Any) -> Never {
    let data = (try? JSONSerialization.data(withJSONObject: v, options: [])) ?? Data("{}".utf8)
    FileHandle.standardOutput.write(data)
    FileHandle.standardOutput.write(Data("\n".utf8))
    exit(0)
}

guard argv.count >= 2 else {
    FileHandle.standardError.write(Data("usage: look-helper context|read|scroll|restore …\n".utf8))
    exit(64)
}
if argv[1] == "trust" {
    // shows macOS's own "allow Iris" prompt and adds it to the list
    let opts = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
    emit(["trusted": AXIsProcessTrustedWithOptions(opts)])
}

// ---------------------------------------------------------------- OCR (no Accessibility needed)

// Lines in reading order, boxes as fractions of the picture with the origin top-left.
func recognize(_ image: CGImage) -> [[String: Any]] {
    let req = VNRecognizeTextRequest()
    req.recognitionLevel = .accurate
    req.usesLanguageCorrection = true
    req.automaticallyDetectsLanguage = true
    do {
        try VNImageRequestHandler(cgImage: image, options: [:]).perform([req])
    } catch {
        return []
    }
    return (req.results ?? []).compactMap { o in
        guard let c = o.topCandidates(1).first else { return nil }
        let b = o.boundingBox
        return ["t": c.string, "c": Double(c.confidence), "x": b.minX, "y": 1 - b.maxY, "w": b.width, "h": b.height]
    }
}

if argv[1] == "ocr" {
    guard let path = positional.first else { emit(["error": "No file to read."]) }
    let url = URL(fileURLWithPath: (path as NSString).expandingTildeInPath)
    let maxPages = max(1, Int(opts["pages"] ?? "") ?? 30)
    if url.pathExtension.lowercased() == "pdf" {
        guard let doc = PDFDocument(url: url) else { emit(["error": "Couldn't open \(path) as a PDF."]) }
        var pages: [[String: Any]] = []
        for i in 0..<min(doc.pageCount, maxPages) {
            guard let page = doc.page(at: i) else { continue }
            let s = (page.string ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if s.count >= 20 {
                pages.append(["page": i + 1, "source": "text", "text": s])
                continue
            }
            // a scanned page: render it at twice its size and read it
            let box = page.bounds(for: .mediaBox)
            let img = page.thumbnail(of: NSSize(width: box.width * 2, height: box.height * 2), for: .mediaBox)
            guard let cg = img.cgImage(forProposedRect: nil, context: nil, hints: nil) else { continue }
            pages.append(["page": i + 1, "source": "ocr", "width": cg.width, "height": cg.height, "lines": recognize(cg)])
        }
        emit(["pages": pages, "page_count": doc.pageCount])
    }
    guard let src = CGImageSourceCreateWithURL(url as CFURL, nil), let cg = CGImageSourceCreateImageAtIndex(src, 0, nil) else {
        emit(["error": "Couldn't open \(path) as a picture or PDF."])
    }
    emit(["pages": [["page": 1, "source": "ocr", "width": cg.width, "height": cg.height, "lines": recognize(cg)]], "page_count": 1])
}

// ---------------------------------------------------------------- finding files (Spotlight; no Accessibility needed)

let home = NSHomeDirectory()
let iCloudRoot = home + "/Library/Mobile Documents/com~apple~CloudDocs"

/// Where a file is, the way the person thinks of it ("iCloud Drive/Academic", "~/Downloads").
func friendlyFolder(_ path: String) -> String {
    let dir = (path as NSString).deletingLastPathComponent
    if dir.hasPrefix(iCloudRoot) { return "iCloud Drive" + dir.dropFirst(iCloudRoot.count) }
    if dir.hasPrefix(home + "/Library/Mobile Documents/") {
        let rest = dir.dropFirst((home + "/Library/Mobile Documents/").count)
        let app = rest.split(separator: "/").first.map { String($0).components(separatedBy: "~").last ?? "" } ?? ""
        let tail = rest.split(separator: "/").dropFirst().filter { $0 != "Documents" }.joined(separator: "/")
        return "iCloud Drive (\(app))" + (tail.isEmpty ? "" : "/" + tail)
    }
    if dir.hasPrefix(home + "/Library/Mail") { return "Mail" }
    if dir.hasPrefix(home) { return "~" + dir.dropFirst(home.count) }
    return dir
}

/// Paths that are never what someone means by "my files": app internals, caches, code dependencies.
func isNoise(_ path: String) -> Bool {
    if path.hasPrefix(home + "/Library/") && !path.hasPrefix(home + "/Library/Mobile Documents/") && !path.hasPrefix(home + "/Library/Mail/") {
        return true
    }
    let noise: Set<String> = ["node_modules", "site-packages", "dist-packages", "venv", "__pycache__", "vendor", "Pods", "DerivedData", "bower_components"]
    for c in path.split(separator: "/") {
        if c.hasPrefix(".") || noise.contains(String(c)) { return true }
    }
    return path.contains(".app/Contents/") || path.contains("/go/pkg/mod/") || path.contains("/target/release/") || path.contains("/target/debug/")
}

let stopWords: Set<String> = ["the", "a", "an", "my", "of", "for", "to", "in", "on", "and", "or", "with", "from", "at", "by", "is", "it", "this", "that", "one", "file", "files"]

/// The words of a query worth matching: lowercase, no stop words, at least 2 characters.
func queryWords(_ q: String) -> [String] {
    q.lowercased()
        .components(separatedBy: CharacterSet.alphanumerics.inverted)
        .filter { $0.count >= 2 && !stopWords.contains($0) }
}

func spotlightEscape(_ w: String) -> String {
    w.replacingOccurrences(of: "\\", with: "").replacingOccurrences(of: "\"", with: "").replacingOccurrences(of: "*", with: "")
}

func kindClause(_ kind: String) -> String? {
    switch kind.lowercased() {
    case "pdf": return "kMDItemContentTypeTree == \"com.adobe.pdf\""
    case "image", "photo", "picture": return "kMDItemContentTypeTree == \"public.image\""
    case "folder": return "kMDItemContentTypeTree == \"public.folder\""
    case "email", "mail": return "kMDItemContentType == \"com.apple.mail.emlx\""
    case "presentation", "slides": return "kMDItemContentTypeTree == \"public.presentation\""
    case "spreadsheet", "sheet": return "kMDItemContentTypeTree == \"public.spreadsheet\""
    case "audio", "music": return "kMDItemContentTypeTree == \"public.audio\""
    case "video", "movie": return "kMDItemContentTypeTree == \"public.movie\""
    case "app", "application": return "kMDItemContentTypeTree == \"com.apple.application-bundle\""
    case "document", "doc":
        return "(kMDItemContentTypeTree == \"public.composite-content\" || kMDItemContentTypeTree == \"public.text\" || kMDItemContentTypeTree == \"com.adobe.pdf\" || kMDItemContentTypeTree == \"public.presentation\" || kMDItemContentTypeTree == \"public.spreadsheet\")"
    default: return nil
    }
}

struct Hit {
    let path: String
    var queries: Set<Int> = []
    var name = ""
    var kind = ""
    var contentType = ""
    var modified: Date?
    var used: Date?
    var size: Int64 = 0
    var score = 0.0
    var snippet = ""
}

struct Row {
    let path: String
    let name: String
    let kind: String
    let contentType: String
    let modified: Date?
    let used: Date?
    let size: Int64
}

/// Paths matching one query: every word starts a word in the file's name, text or metadata
/// (`**` is the attribute set Spotlight's own search box uses; it's index-backed and fast).
func spotlight(_ q: String, kind: String?, days: Int?, scope: String) -> [Row] {
    let ws = queryWords(q)
    if ws.isEmpty { return [] }
    var parts = ws.map { "(** == \"\(spotlightEscape($0))*\"cdw)" }
    if let k = kind.flatMap(kindClause) { parts.append(k) }
    if let d = days, d > 0 { parts.append("kMDItemContentModificationDate >= $time.today(-\(d))") }
    // (kMDItemPath can't be a value-list attribute; it's read from the item below)
    let attrs = [kMDItemFSName, kMDItemKind, kMDItemContentType, kMDItemContentModificationDate, kMDItemLastUsedDate, kMDItemFSSize] as CFArray
    guard let query = MDQueryCreate(kCFAllocatorDefault, parts.joined(separator: " && ") as CFString, attrs, nil) else { return [] }
    MDQuerySetSearchScope(query, [scope] as CFArray, 0)
    MDQuerySetMaxCount(query, 1000)
    guard MDQueryExecute(query, CFOptionFlags(kMDQuerySynchronous.rawValue)) else { return [] }
    func value(_ attr: CFString, _ i: Int) -> AnyObject? {
        MDQueryGetAttributeValueOfResultAtIndex(query, attr, i).map { Unmanaged<AnyObject>.fromOpaque($0).takeUnretainedValue() }
    }
    var out: [Row] = []
    for i in 0..<MDQueryGetResultCount(query) {
        guard let raw = MDQueryGetResultAtIndex(query, i) else { continue }
        let item = Unmanaged<MDItem>.fromOpaque(raw).takeUnretainedValue()
        guard let path = MDItemCopyAttribute(item, kMDItemPath) as? String, !isNoise(path) else { continue }
        out.append(Row(path: path,
                       name: (value(kMDItemFSName, i) as? String) ?? (path as NSString).lastPathComponent,
                       kind: (value(kMDItemKind, i) as? String) ?? "",
                       contentType: (value(kMDItemContentType, i) as? String) ?? "",
                       modified: value(kMDItemContentModificationDate, i) as? Date,
                       used: value(kMDItemLastUsedDate, i) as? Date,
                       size: (value(kMDItemFSSize, i) as? NSNumber)?.int64Value ?? 0))
    }
    return out
}

/// Plain text of a file, for snippets and for reading it whole. `pages` limits PDFs; with
/// `stopAt`, a PDF stops at the first page that has one of those words.
func fileText(_ path: String, pages: Int, maxChars: Int, stopAt needle: [String] = [], onlyLocal: Bool = false) -> (text: String, pageCount: Int, scanned: Bool) {
    let url = URL(fileURLWithPath: path)
    let ext = url.pathExtension.lowercased()
    let rv = try? url.resourceValues(forKeys: [.isDirectoryKey, .isUbiquitousItemKey, .ubiquitousItemDownloadingStatusKey])
    if rv?.isDirectory == true && ext != "rtfd" { return ("", 0, false) }
    // an iCloud file that isn't on this Mac: reading it would download it (and can stall), so a
    // snippet just goes without
    if onlyLocal, rv?.isUbiquitousItem == true, let st = rv?.ubiquitousItemDownloadingStatus, st != .current { return ("", 0, false) }
    if ext == "pdf" {
        guard let doc = PDFDocument(url: url) else { return ("", 0, false) }
        var out = ""
        var textPages = 0
        for i in 0..<min(doc.pageCount, pages) {
            let s = (doc.page(at: i)?.string ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if s.count >= 20 { textPages += 1 }
            if doc.pageCount > 1 { out += "--- page \(i + 1) ---\n" }
            out += s + "\n"
            if out.count >= maxChars { break }
            if !needle.isEmpty, needle.contains(where: { s.lowercased().contains($0) }) { break }
        }
        return (String(out.prefix(maxChars)), doc.pageCount, textPages == 0 && doc.pageCount > 0)
    }
    if ["rtf", "rtfd", "doc", "docx", "odt", "wordml"].contains(ext) {
        let s = (try? NSAttributedString(url: url, options: [:], documentAttributes: nil))?.string ?? ""
        return (String(s.prefix(maxChars)), 1, false)
    }
    // anything else that reads as text (notes, emails, html, code, csv, ics…)
    guard let h = FileHandle(forReadingAtPath: path) else { return ("", 0, false) }
    defer { try? h.close() }
    guard let data = (try? h.read(upToCount: maxChars * 4)) ?? nil else { return ("", 0, false) }
    if data.prefix(4096).contains(0) { return ("", 0, false) } // binary
    guard var s = String(data: data, encoding: .utf8) ?? String(data: data, encoding: .isoLatin1) else { return ("", 0, false) }
    if ["html", "htm", "webarchive", "emlx", "eml"].contains(ext) {
        s = s.replacingOccurrences(of: "<style[\\s\\S]*?</style>|<script[\\s\\S]*?</script>", with: " ", options: .regularExpression)
            .replacingOccurrences(of: "<[^>]+>", with: " ", options: .regularExpression)
            .replacingOccurrences(of: "&nbsp;", with: " ").replacingOccurrences(of: "&amp;", with: "&")
    }
    return (String(s.prefix(maxChars)), 1, false)
}

/// A stretch of text (about 300 characters) where the most different query words meet; ties go
/// to longer words, which tell more ("itinerary" over "dec").
func snippet(in text: String, for ws: [String]) -> String {
    let flat = Array(text.replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression))
    let low = String(flat).lowercased()
    let lowChars = Array(low)
    guard lowChars.count == flat.count else { return String(String(flat).prefix(300)) }
    // where each word occurs (character offsets), at most 300 times each
    var hits: [(at: Int, word: Int)] = []
    for (wi, w) in ws.enumerated() {
        var from = low.startIndex
        var n = 0
        while n < 300, let r = low.range(of: w, range: from..<low.endIndex) {
            hits.append((low.distance(from: low.startIndex, to: r.lowerBound), wi))
            from = r.upperBound
            n += 1
        }
    }
    guard !hits.isEmpty else { return String(String(flat).prefix(220)) }
    hits.sort { $0.at < $1.at }
    let span = 260
    var best = (score: -1, at: 0)
    var j = 0
    for i in hits.indices {
        while hits[i].at - hits[j].at > span { j += 1 }
        let words = Set(hits[j...i].map(\.word))
        let score = words.count * 100 + words.reduce(0) { $0 + ws[$1].count }
        if score > best.score { best = (score, hits[j].at) }
    }
    let start = max(0, best.at - 40)
    let end = min(flat.count, start + span + 80)
    return (start > 0 ? "…" : "") + String(flat[start..<end]).trimmingCharacters(in: .whitespaces) + (end < flat.count ? "…" : "")
}

if argv[1] == "find" {
    let t0 = Date()
    guard let raw = positional.first?.data(using: .utf8), let req = (try? JSONSerialization.jsonObject(with: raw)) as? [String: Any] else {
        emit(["error": "find needs a JSON request."])
    }
    var queries = (req["queries"] as? [String]) ?? []
    if let q = req["query"] as? String { queries.insert(q, at: 0) }
    queries = queries.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !queryWords($0).isEmpty }
    if queries.isEmpty { emit(["error": "Give at least one query with a real word in it."]) }
    let kind = (req["kind"] as? String).flatMap { $0.isEmpty || $0 == "any" ? nil : $0 }
    let days = req["days"] as? Int
    let limit = min(max((req["limit"] as? Int) ?? 15, 1), 40)
    var scope = home
    if let f = req["folder"] as? String, !f.isEmpty {
        var p = (f as NSString).expandingTildeInPath
        if f.hasPrefix("iCloud Drive") { p = iCloudRoot + f.dropFirst("iCloud Drive".count) }
        if FileManager.default.fileExists(atPath: p) { scope = p }
    }
    let wantSnippets = (req["snippets"] as? Bool) ?? true

    // every query runs at once; a file found by more of them ranks higher
    var perQuery = [[Row]](repeating: [], count: queries.count)
    let lock = NSLock()
    DispatchQueue.concurrentPerform(iterations: queries.count) { i in
        let r = spotlight(queries[i], kind: kind, days: days, scope: scope)
        lock.lock(); perQuery[i] = r; lock.unlock()
    }
    var hits: [String: Hit] = [:]
    for (qi, rows) in perQuery.enumerated() {
        for row in rows {
            if hits[row.path] == nil {
                var h = Hit(path: row.path)
                h.name = row.name
                h.kind = row.kind
                h.contentType = row.contentType
                h.modified = row.modified
                h.used = row.used
                h.size = row.size
                hits[row.path] = h
            }
            hits[row.path]!.queries.insert(qi)
        }
    }
    let allWords = Array(Set(queries.flatMap(queryWords)))
    let now = Date()
    let userFolders = [iCloudRoot, home + "/Documents", home + "/Desktop", home + "/Downloads"]
    let codeExt: Set<String> = ["js", "ts", "tsx", "jsx", "json", "py", "rs", "go", "java", "c", "h", "cpp", "swift", "rb", "php", "map", "lock", "yml", "yaml", "toml", "xml", "css", "scss"]
    // A word that matches few files tells more than one that matches hundreds (inverse document
    // frequency), and a match in the name counts five times one somewhere in the text: so the
    // "AP Psychology" folder beats a textbook that mentions psychology, resources and assignments.
    let idf = perQuery.map { log(1 + 5000 / Double(max($0.count, 1))) }
    let queryWordsList = queries.map(queryWords)
    let preferFolders = (req["prefer"] as? String) == "folder"
    for (p, var h) in hits {
        let name = h.name.lowercased()
        let dir = ((p as NSString).deletingLastPathComponent).lowercased()
        var s = 0.0
        for qi in h.queries {
            let ws = queryWordsList[qi]
            let inName = Double(ws.filter { name.contains($0) }.count)
            let inDir = Double(ws.filter { !name.contains($0) && dir.contains($0) }.count)
            let n = Double(max(ws.count, 1))
            s += idf[qi] * (1 + 4 * inName / n + 0.6 * inDir / n)
        }
        // books and long forms mention every word somewhere; a match there means less
        if h.size > 8_000_000 { s *= 0.6 }
        if userFolders.contains(where: { p.hasPrefix($0) }) { s += 1 } else if p.hasPrefix(home + "/Library/Mail") { s += 0.6 }
        if let r = h.used ?? h.modified {
            let age = now.timeIntervalSince(r) / 86400
            s += age < 30 ? 1 : age < 365 ? 0.5 : 0
        }
        if codeExt.contains((p as NSString).pathExtension.lowercased()) { s *= 0.3 } // source code is rarely the file someone means
        if h.contentType == "public.folder" {
            if allWords.contains(where: { name.contains($0) }) { s += 1.5 }
            if preferFolders { s *= 2 }
        }
        h.score = s
        hits[p] = h
    }
    var top = hits.values.sorted { $0.score != $1.score ? $0.score > $1.score : ($0.used ?? $0.modified ?? .distantPast) > ($1.used ?? $1.modified ?? .distantPast) }
    top = Array(top.prefix(limit))
    if wantSnippets {
        let needles = allWords.filter { $0.count >= 4 }
        DispatchQueue.concurrentPerform(iterations: top.count) { i in
            let (path, type) = (top[i].path, top[i].contentType)
            guard type != "public.folder" else { return }
            let d = fileText(path, pages: 40, maxChars: 200_000, stopAt: needles, onlyLocal: true)
            if !d.text.isEmpty {
                let sn = snippet(in: d.text, for: allWords)
                lock.lock(); top[i].snippet = sn; lock.unlock()
            }
        }
    }
    let iso = ISO8601DateFormatter()
    iso.formatOptions = [.withFullDate]
    let rows: [[String: Any]] = top.map { h in
        var r: [String: Any] = ["path": h.path, "name": h.name, "folder": friendlyFolder(h.path), "kind": h.contentType == "public.folder" ? "Folder" : h.kind,
                                "matched": h.queries.sorted().map { queries[$0] }]
        if let m = h.modified { r["modified"] = iso.string(from: m) }
        if let u = h.used { r["opened"] = iso.string(from: u) }
        if h.size > 0 && h.contentType != "public.folder" { r["size"] = h.size }
        if !h.snippet.isEmpty { r["snippet"] = h.snippet }
        return r
    }
    emit(["results": rows, "found": hits.count, "ms": Int(Date().timeIntervalSince(t0) * 1000)])
}

if argv[1] == "text" {
    guard let path = positional.first.map({ ($0 as NSString).expandingTildeInPath }) else { emit(["error": "No file to read."]) }
    var isDir: ObjCBool = false
    guard FileManager.default.fileExists(atPath: path, isDirectory: &isDir) else { emit(["error": "\(path) doesn't exist."]) }
    if isDir.boolValue { emit(["error": "\(path) is a folder; list it instead."]) }
    let pages = max(1, Int(opts["pages"] ?? "") ?? 50)
    let maxChars = max(1000, Int(opts["max"] ?? "") ?? 60_000)
    let d = fileText(path, pages: pages, maxChars: maxChars)
    emit(["text": d.text, "page_count": d.pageCount, "scanned": d.scanned, "truncated": d.text.count >= maxChars || d.pageCount > pages])
}

guard AXIsProcessTrusted() else {
    FileHandle.standardError.write(Data("Accessibility is not allowed\n".utf8))
    exit(2)
}

// ---------------------------------------------------------------- AX helpers

func attr(_ e: AXUIElement, _ name: String) -> AnyObject? {
    var v: AnyObject?
    return AXUIElementCopyAttributeValue(e, name as CFString, &v) == .success ? v : nil
}

func point(_ v: AnyObject?) -> CGPoint? {
    guard let v, CFGetTypeID(v) == AXValueGetTypeID() else { return nil }
    var p = CGPoint.zero
    return AXValueGetValue(v as! AXValue, .cgPoint, &p) ? p : nil
}

func size(_ v: AnyObject?) -> CGSize? {
    guard let v, CFGetTypeID(v) == AXValueGetTypeID() else { return nil }
    var s = CGSize.zero
    return AXValueGetValue(v as! AXValue, .cgSize, &s) ? s : nil
}

func range(_ v: AnyObject?) -> CFRange? {
    guard let v, CFGetTypeID(v) == AXValueGetTypeID() else { return nil }
    var r = CFRange()
    return AXValueGetValue(v as! AXValue, .cfRange, &r) ? r : nil
}

func frame(_ e: AXUIElement) -> CGRect? {
    guard let p = point(attr(e, kAXPositionAttribute)), let s = size(attr(e, kAXSizeAttribute)) else { return nil }
    return CGRect(origin: p, size: s)
}

func text(_ v: AnyObject?) -> String? {
    if let s = v as? String { return s }
    if let a = v as? NSAttributedString { return a.string }
    if let n = v as? NSNumber, CFGetTypeID(n) != CFBooleanGetTypeID() { return n.stringValue }
    return nil
}

func children(_ e: AXUIElement) -> [AXUIElement] {
    (attr(e, kAXChildrenAttribute) as? [AXUIElement]) ?? []
}

/// Several attributes in one round trip (much faster on big trees).
let fetchNames = [kAXRoleAttribute, kAXSubroleAttribute, kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute,
                  kAXPositionAttribute, kAXSizeAttribute, kAXChildrenAttribute] as [String]

struct Node {
    var role = "", subrole = "", title = "", desc = ""
    var value: AnyObject?
    var frame: CGRect?
    var kids: [AXUIElement] = []
}

func fetch(_ e: AXUIElement) -> Node {
    var out: CFArray?
    var n = Node()
    guard AXUIElementCopyMultipleAttributeValues(e, fetchNames as CFArray, [], &out) == .success,
          let vals = out as? [AnyObject], vals.count == fetchNames.count else { return n }
    func ok(_ v: AnyObject) -> AnyObject? { CFGetTypeID(v) == AXValueGetTypeID() && AXValueGetType(v as! AXValue) == .axError ? nil : v }
    n.role = (ok(vals[0]) as? String) ?? ""
    n.subrole = (ok(vals[1]) as? String) ?? ""
    n.title = text(ok(vals[2])) ?? ""
    n.desc = text(ok(vals[3])) ?? ""
    n.value = ok(vals[4])
    if let p = point(ok(vals[5])), let s = size(ok(vals[6])) { n.frame = CGRect(origin: p, size: s) }
    n.kids = (ok(vals[7]) as? [AXUIElement]) ?? []
    return n
}

/// A box in screenshot pixels, for the model to point at.
func where_(_ r: CGRect) -> String? {
    let c = CGPoint(x: r.midX, y: r.midY)
    for s in shots where c.x >= s.x && c.y >= s.y && c.x < s.x + s.w && c.y < s.y + s.h {
        let kx = s.iw / s.w, ky = s.ih / s.h
        return "@screen\(s.index + 1) \(Int((r.minX - s.x) * kx)),\(Int((r.minY - s.y) * ky)) \(Int(r.width * kx))x\(Int(r.height * ky))"
    }
    return nil
}

func oneLine(_ s: String, _ max: Int = 300) -> String {
    var t = s.replacingOccurrences(of: "\n", with: " ").replacingOccurrences(of: "\t", with: " ")
    while t.contains("  ") { t = t.replacingOccurrences(of: "  ", with: " ") }
    t = t.trimmingCharacters(in: .whitespaces)
    return t.count > max ? String(t.prefix(max)) + "…" : t
}

func shortRole(_ r: String) -> String {
    switch r {
    case "AXPopUpButton": return "popup"
    case "AXMenuButton": return "menu"
    case "AXCheckBox": return "checkbox"
    case "AXRadioButton": return "radio"
    case "AXTextField", "AXComboBox", "AXSearchField": return "field"
    case "AXTextArea": return "text"
    case "AXStaticText": return "text"
    case "AXOutlineRow", "AXRow": return "row"
    case "AXTabGroup": return "tabs"
    default: return r.hasPrefix("AX") ? String(r.dropFirst(2)).lowercased() : r.lowercased()
    }
}

/// Roles that are only containers: no line of their own, no extra indent.
let wrappers: Set<String> = ["AXGroup", "AXUnknown", "AXSplitGroup", "AXScrollArea", "AXLayoutArea", "AXLayoutItem",
                             "AXGenericElement", "AXSection", "AXArticle", "AXLandmarkMain", "AXList", "AXBrowser", "AXCell"]
/// Roles never worth reading.
let skipped: Set<String> = ["AXScrollBar", "AXSplitter", "AXValueIndicator", "AXGrowArea", "AXColumn", "AXMenuBar", "AXRuler"]
/// Controls shown as one line with their label; their insides aren't walked.
let leaves: Set<String> = ["AXButton", "AXLink", "AXMenuButton", "AXPopUpButton", "AXCheckBox", "AXRadioButton", "AXTab",
                           "AXMenuItem", "AXDisclosureTriangle", "AXIncrementor", "AXSlider", "AXColorWell", "AXDateField"]

// ---------------------------------------------------------------- the walker

final class Walker {
    var out = ""
    var used = 0
    let budget: Int
    var cut = 0
    var nodes = 0
    let maxNodes = 8000
    let deadline: Date
    var stopped = false
    var lastVisible: Bool? = nil
    var areaText = 0
    var emptyWebArea = false

    init(budget: Int, seconds: Double) {
        self.budget = budget
        deadline = Date().addingTimeInterval(seconds)
    }

    var full: Bool { used >= budget }

    func put(_ depth: Int, _ s: String) {
        if full { cut += s.count; return }
        let line = String(repeating: "  ", count: min(depth, 12)) + s + "\n"
        out += line
        used += line.count
    }

    /// A long text, whole if it fits; otherwise the part around `focus` (what's in view).
    func block(_ s: String, focus: NSRange? = nil) {
        let room = budget - used
        if room <= 0 { cut += s.count; return }
        let ns = s as NSString
        if ns.length <= room {
            out += "<<<\n" + s + "\n>>>\n"
            used += ns.length + 9
            return
        }
        var start = 0
        if let f = focus, f.location != NSNotFound {
            start = max(0, min(ns.length - room, f.location - max(0, room - f.length) / 2))
        }
        var r = ns.rangeOfComposedCharacterSequences(for: NSRange(location: start, length: room))
        r.length = min(r.length, ns.length - r.location)
        let before = r.location, after = ns.length - r.location - r.length
        var t = "<<<\n"
        if before > 0 { t += "(…\(before) earlier characters not included)\n" }
        t += ns.substring(with: r)
        if after > 0 { t += "\n(…\(after) more characters not included)" }
        out += t + "\n>>>\n"
        used += room
    }

    /// Marks where the reading crosses from what's in view to what's scrolled away.
    func mark(_ depth: Int, visible: Bool) {
        if lastVisible != nil && lastVisible != visible {
            put(depth, visible ? "— in view —" : "— not in view (scrolled away) —")
        }
        lastVisible = visible
    }

    /// All the text under an element, for a one-line label.
    func gather(_ e: AXUIElement, _ depth: Int = 0, _ acc: inout String) {
        if depth > 6 || acc.count > 300 { return }
        let n = fetch(e)
        nodes += 1
        for s in [n.title, text(n.value) ?? "", n.desc] where !s.isEmpty && !acc.contains(s) {
            if !acc.isEmpty { acc += " " }
            acc += s
        }
        for k in n.kids { gather(k, depth + 1, &acc) }
    }

    func label(_ n: Node, _ e: AXUIElement) -> String {
        var l = n.title
        if l.isEmpty, let v = text(n.value), !v.isEmpty, n.role != "AXCheckBox" && n.role != "AXRadioButton" { l = v }
        if l.isEmpty { l = n.desc }
        if l.isEmpty { var acc = ""; for k in n.kids { gather(k, 1, &acc) }; l = acc }
        return oneLine(l)
    }

    func walk(_ e: AXUIElement, _ depth: Int, clip: CGRect) {
        if stopped { return }
        nodes += 1
        if nodes > maxNodes || Date() > deadline {
            stopped = true
            put(depth, "(stopped reading here: the window is very big)")
            return
        }
        if full { return }
        let n = fetch(e)
        if skipped.contains(n.role) { return }
        let visible = n.frame.map { $0.width > 0 && $0.height > 0 && $0.intersects(clip) } ?? false
        let at = visible ? n.frame.flatMap(where_).map { " " + $0 } ?? "" : ""
        var clip = clip
        if n.role == "AXScrollArea", let f = n.frame { clip = clip.intersection(f) }

        switch n.role {
        case "AXSecureTextField":
            put(depth, "[password field]\(at)")
            return
        case "AXTextArea", "AXTextField", "AXComboBox", "AXSearchField":
            let v = text(n.value) ?? ""
            let name = oneLine(n.title.isEmpty ? n.desc : n.title, 80)
            if n.role == "AXTextArea" || v.count > 200 {
                mark(depth, visible: visible)
                var head = "[text\(name.isEmpty ? "" : " \"\(name)\"")]\(at) \(v.count) chars"
                var focus: NSRange? = nil
                if let r = range(attr(e, kAXVisibleCharacterRangeAttribute)), r.length > 0, r.length < v.utf16.count {
                    focus = NSRange(location: r.location, length: r.length)
                    let ns = v as NSString
                    let before = ns.substring(to: min(r.location, ns.length))
                    let first = before.components(separatedBy: "\n").count
                    let last = first + ns.substring(with: NSRange(location: r.location, length: min(r.length, ns.length - r.location))).components(separatedBy: "\n").count - 1
                    let total = v.components(separatedBy: "\n").count
                    head += ", only lines \(first)–\(last) of \(total) are in view (the rest is scrolled away)"
                }
                put(depth, head + ":")
                areaText += v.count
                block(v, focus: focus)
            } else {
                mark(depth, visible: visible)
                put(depth, "[field\(name.isEmpty ? "" : " \"\(name)\"")]\(at) \(v.isEmpty ? "(empty)" : "\"\(oneLine(v))\"")")
            }
            return
        case "AXStaticText":
            let v = oneLine(text(n.value) ?? n.title, 2000)
            if !v.isEmpty {
                mark(depth, visible: visible)
                put(depth, v)
            }
            return
        case "AXImage":
            let d = oneLine(n.desc.isEmpty ? n.title : n.desc, 160)
            if !d.isEmpty { mark(depth, visible: visible); put(depth, "[image] \(d)\(at)") }
            return
        case "AXRow", "AXOutlineRow":
            var acc = ""
            for k in n.kids { gather(k, 1, &acc) }
            let s = oneLine(acc)
            if !s.isEmpty {
                mark(depth, visible: visible)
                let sel = (attr(e, kAXSelectedAttribute) as? Bool) == true ? " (selected)" : ""
                put(depth, "[row] \(s)\(sel)\(at)")
            }
            return
        case "AXWebArea":
            var head = "[page]"
            if !n.title.isEmpty { head += " \"\(oneLine(n.title, 120))\"" }
            if let u = attr(e, "AXURL") as? URL { head += " \(u.absoluteString)" }
            put(depth, head)
            if n.kids.isEmpty { emptyWebArea = true }
            for k in n.kids { walk(k, depth + 1, clip: clip) }
            return
        default:
            break
        }

        if leaves.contains(n.role) {
            // the close / minimise / zoom dots and the like
            if ["AXCloseButton", "AXMinimizeButton", "AXZoomButton", "AXFullScreenButton"].contains(n.subrole) { return }
            let l = label(n, e)
            if l.isEmpty { return } // an icon with no name tells the model nothing
            var s = "[\(shortRole(n.role))] \"\(l)\""
            if n.role == "AXCheckBox" || n.role == "AXRadioButton", let on = n.value as? NSNumber { s += on.intValue == 1 ? " (on)" : " (off)" }
            if n.role == "AXPopUpButton" || n.role == "AXSlider", let v = text(n.value), !v.isEmpty, v != l { s += " = \(oneLine(v, 80))" }
            mark(depth, visible: visible)
            put(depth, s + at)
            return
        }

        var next = depth
        if !wrappers.contains(n.role) || !n.title.isEmpty {
            let l = oneLine(n.title.isEmpty ? n.desc : n.title, 160)
            if n.role == "AXHeading" {
                var acc = ""
                if l.isEmpty { for k in n.kids { gather(k, 1, &acc) } }
                mark(depth, visible: visible)
                put(depth, "# " + (l.isEmpty ? oneLine(acc) : l) + at)
                return
            }
            if !l.isEmpty || ["AXToolbar", "AXTable", "AXOutline", "AXTabGroup", "AXSheet", "AXDialog"].contains(n.role) {
                put(depth, "[\(shortRole(n.role))]\(l.isEmpty ? "" : " \"\(l)\"")\(at)")
                next = depth + 1
            }
        }
        // tables: AXRows lists every row, also ones that aren't drawn
        var kids = n.kids
        if n.role == "AXTable" || n.role == "AXOutline", let rows = attr(e, kAXRowsAttribute) as? [AXUIElement], rows.count > 0 {
            kids = kids.filter { (attr($0, kAXRoleAttribute) as? String) != "AXRow" && (attr($0, kAXRoleAttribute) as? String) != "AXOutlineRow" } + rows
        }
        for k in kids { walk(k, next, clip: clip) }
    }
}

// ---------------------------------------------------------------- windows

struct Win {
    let pid: pid_t
    let app: String
    let id: CGWindowID
    let bounds: CGRect
}

/// Normal windows on screen, front to back, not ours, not hidden behind a bigger one in front.
func screenWindows(exclude: pid_t) -> [Win] {
    let list = (CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]]) ?? []
    var wins: [Win] = []
    var covers: [CGRect] = []
    for w in list {
        guard (w[kCGWindowLayer as String] as? Int) == 0,
              let pid = w[kCGWindowOwnerPID as String] as? pid_t, pid != exclude,
              (w[kCGWindowAlpha as String] as? Double ?? 1) > 0.05,
              let b = w[kCGWindowBounds as String] as? [String: Any],
              let r = CGRect(dictionaryRepresentation: b as CFDictionary),
              r.width > 120, r.height > 80 else { continue }
        let app = (w[kCGWindowOwnerName as String] as? String) ?? "?"
        if ["Window Server", "Dock", "Iris"].contains(app) { continue }
        if covers.contains(where: { $0.contains(r) }) { continue }
        covers.append(r)
        wins.append(Win(pid: pid, app: app, id: (w[kCGWindowNumber as String] as? CGWindowID) ?? 0, bounds: r))
    }
    return wins
}

func appElement(_ pid: pid_t) -> AXUIElement {
    let app = AXUIElementCreateApplication(pid)
    AXUIElementSetMessagingTimeout(app, 0.5)
    // Chromium and Electron apps only build their accessibility tree when asked
    AXUIElementSetAttributeValue(app, "AXManualAccessibility" as CFString, kCFBooleanTrue)
    return app
}

func axWindow(_ app: AXUIElement, _ w: Win) -> AXUIElement? {
    let all = (attr(app, kAXWindowsAttribute) as? [AXUIElement]) ?? []
    for a in all {
        var id: CGWindowID = 0
        if _AXUIElementGetWindow(a, &id) == .success, id == w.id { return a }
    }
    for a in all {
        if let f = frame(a), abs(f.minX - w.bounds.minX) < 3, abs(f.minY - w.bounds.minY) < 3,
           abs(f.width - w.bounds.width) < 3 { return a }
    }
    return attr(app, kAXFocusedWindowAttribute).map { $0 as! AXUIElement }
}

/// The document a window shows, when it's a file worth reading whole.
func documentText(_ win: AXUIElement, alreadyRead: Int) -> (String, String)? {
    guard let s = attr(win, kAXDocumentAttribute) as? String, let url = URL(string: s), url.isFileURL else { return nil }
    let path = url.path
    if url.pathExtension.lowercased() == "pdf" {
        guard let doc = PDFDocument(url: url), let t = doc.string, !t.isEmpty else { return nil }
        return (path, t)
    }
    if alreadyRead > 500 { return nil } // its text is already in the window
    guard let attrs = try? FileManager.default.attributesOfItem(atPath: path),
          let size = attrs[.size] as? Int, size < 2_000_000,
          let data = FileManager.default.contents(atPath: path),
          let t = String(data: data, encoding: .utf8), !t.contains("\u{0}") else { return nil }
    return (path, t)
}

func readWindow(_ app: AXUIElement, _ win: AXUIElement, appName: String, front: Bool, bounds: CGRect?, budget: Int) -> String {
    let title = (attr(win, kAXTitleAttribute) as? String) ?? ""
    let wb = bounds ?? frame(win) ?? .zero
    let minimized = (attr(win, kAXMinimizedAttribute) as? Bool) == true
    func pass() -> Walker {
        let w = Walker(budget: budget, seconds: 1.6)
        var head = "[window] \(appName)"
        if !title.isEmpty { head += " — \"\(oneLine(title, 140))\"" }
        if front { head += " (front)" }
        if minimized { head += " (minimized)" }
        w.put(0, head)
        for k in children(win) { w.walk(k, 1, clip: minimized ? .zero : wb) }
        return w
    }
    var w = pass()
    if w.emptyWebArea {
        // the page's tree was just switched on; give it a moment to build
        Thread.sleep(forTimeInterval: 0.45)
        w = pass()
    }
    if let (path, t) = documentText(win, alreadyRead: w.areaText) {
        w.put(1, "[file] \(path), \(t.count) chars:")
        w.block(t)
    }
    if w.cut > 0 { w.out += "(…the rest of this window was left out, about \(w.cut) more characters)\n" }
    return w.out
}

/// The element at a point, asked of the app whose window is there, so our own
/// see-through overlay on top is never the answer.
func elementAt(_ x: Double, _ y: Double) -> AXUIElement? {
    let p = CGPoint(x: x, y: y)
    let me = pid_t(opts["exclude-pid"] ?? "") ?? 0
    for w in screenWindows(exclude: me) where w.bounds.contains(p) {
        let app = appElement(w.pid)
        var hit: AXUIElement?
        if AXUIElementCopyElementAtPosition(app, Float(x), Float(y), &hit) == .success, let h = hit { return h }
        return nil
    }
    return nil
}

/// The nearest scroll area above an element, and its window's frame.
func scrollAreaAbove(_ e: AXUIElement?) -> (AXUIElement?, CGRect?) {
    var area: AXUIElement? = nil
    var cur = e
    for _ in 0..<40 {
        guard let c = cur else { break }
        let role = attr(c, kAXRoleAttribute) as? String
        if role == "AXScrollArea", area == nil { area = c }
        if role == "AXWindow" { return (area, frame(c)) }
        cur = attr(c, kAXParentAttribute).map { $0 as! AXUIElement }
    }
    return (area, nil)
}

/// Turns the scroll wheel at a point: the pointer goes there, the events carry that
/// location, and the pointer comes back only after they've been delivered.
func wheel(_ x: Double, _ y: Double, _ pixels: Int32) {
    let p = CGPoint(x: x, y: y)
    let saved = CGEvent(source: nil)?.location ?? .zero
    CGWarpMouseCursorPosition(p)
    Thread.sleep(forTimeInterval: 0.03)
    var left = abs(pixels)
    while left > 0 {
        let d = min(left, 400)
        if let e = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: pixels < 0 ? -d : d, wheel2: 0, wheel3: 0) {
            e.location = p
            e.post(tap: .cghidEventTap)
        }
        left -= d
        Thread.sleep(forTimeInterval: 0.03)
    }
    Thread.sleep(forTimeInterval: 0.3)
    CGWarpMouseCursorPosition(saved)
}

// ---------------------------------------------------------------- commands

switch argv[1] {
case "context":
    let exclude = pid_t(opts["exclude-pid"] ?? "") ?? 0
    var budget = Int(opts["budget"] ?? "") ?? 40000
    let wins = Array(screenWindows(exclude: exclude).prefix(3))
    var parts: [String] = []
    var apps: [String] = []
    var apps_cache: [pid_t: AXUIElement] = [:]
    for (i, w) in wins.enumerated() {
        let share = i == 0 ? Int(Double(budget) * 0.7) : budget / max(1, wins.count - i)
        let app = apps_cache[w.pid] ?? appElement(w.pid)
        apps_cache[w.pid] = app
        guard let win = axWindow(app, w) else { continue }
        let t = readWindow(app, win, appName: w.app, front: i == 0, bounds: w.bounds, budget: share)
        budget -= t.count
        parts.append(t)
        if !apps.contains(w.app) { apps.append(w.app) }
        if budget < 500 { break }
    }
    emit(["text": parts.joined(separator: "\n"), "apps": apps])

case "read":
    let want = (opts["app"] ?? positional.first ?? "").lowercased().trimmingCharacters(in: .whitespaces)
    let budget = Int(opts["budget"] ?? "") ?? 120000
    let running = NSWorkspace.shared.runningApplications.filter { $0.activationPolicy == .regular }
    let pick = running.first { ($0.localizedName ?? "").lowercased() == want }
        ?? running.first { ($0.localizedName ?? "").lowercased().hasPrefix(want) }
        ?? running.first { ($0.localizedName ?? "").lowercased().contains(want) }
    guard let target = pick, !want.isEmpty else {
        let names = running.compactMap { $0.localizedName }.joined(separator: ", ")
        emit(["text": "(No running app called \"\(want)\". Running apps: \(names))", "apps": []])
    }
    let name = target.localizedName ?? want
    let app = appElement(target.processIdentifier)
    var wins = (attr(app, kAXWindowsAttribute) as? [AXUIElement]) ?? []
    if wins.isEmpty { Thread.sleep(forTimeInterval: 0.3); wins = (attr(app, kAXWindowsAttribute) as? [AXUIElement]) ?? [] }
    let onScreen = screenWindows(exclude: 0)
    var left = budget
    var parts: [String] = []
    for (i, win) in wins.prefix(8).enumerated() {
        var id: CGWindowID = 0
        let b = _AXUIElementGetWindow(win, &id) == .success ? onScreen.first { $0.id == id }?.bounds : nil
        let t = readWindow(app, win, appName: name, front: i == 0, bounds: b ?? .zero, budget: max(2000, left / max(1, min(wins.count, 8) - i)))
        left -= t.count
        parts.append(t)
        if left < 1000 { break }
    }
    if parts.isEmpty { parts.append("(\(name) has no windows open.)") }
    emit(["text": parts.joined(separator: "\n"), "apps": [name]])

case "scroll":
    let x = Double(opts["x"] ?? "") ?? 0, y = Double(opts["y"] ?? "") ?? 0
    let (area, winFrame) = scrollAreaAbove(elementAt(x, y))
    var areaFrame = area.flatMap(frame) ?? winFrame ?? CGRect(x: x - 400, y: y - 300, width: 800, height: 600)
    if let wf = winFrame { areaFrame = areaFrame.intersection(wf) }
    let areaDict: [String: Double] = ["x": areaFrame.minX, "y": areaFrame.minY, "w": areaFrame.width, "h": areaFrame.height]
    if opts["dry"] != nil { emit(["ok": true, "area": areaDict]) } // just where the view is
    // 1. move the scroll bar through Accessibility: no pointer, no events
    if let a = area, let bar = attr(a, kAXVerticalScrollBarAttribute).map({ $0 as! AXUIElement }),
       let old = (attr(bar, kAXValueAttribute) as? NSNumber)?.doubleValue {
        var settable: DarwinBoolean = false
        AXUIElementIsAttributeSettable(bar, kAXValueAttribute as CFString, &settable)
        let content = (attr(a, kAXContentsAttribute) as? [AXUIElement])?.compactMap(frame).map(\.height).max() ?? 0
        let viewH = areaFrame.height
        let step = content > viewH ? (viewH * 0.85) / (content - viewH) : 0.2
        if settable.boolValue {
            let new = min(1.0, old + step)
            AXUIElementSetAttributeValue(bar, kAXValueAttribute as CFString, NSNumber(value: new))
            Thread.sleep(forTimeInterval: 0.05)
            let now = (attr(bar, kAXValueAttribute) as? NSNumber)?.doubleValue ?? old
            if abs(now - old) > 0.0001 || old >= 0.999 {
                emit(["ok": true, "method": "ax", "token": "ax:\(x):\(y):\(old)", "at_end": now >= 0.999, "area": areaDict])
            }
        }
    }
    // 2. a scroll wheel turn under that point; the pointer goes back where it was
    let dy = Int32(max(100, areaFrame.height * 0.85))
    wheel(x, y, -dy)
    emit(["ok": true, "method": "wheel", "token": "wheel:\(x):\(y):\(dy)", "at_end": false, "area": areaDict])

case "restore":
    let parts = (positional.first ?? "").split(separator: ":").map(String.init)
    guard parts.count == 4, let x = Double(parts[1]), let y = Double(parts[2]), let v = Double(parts[3]) else { emit(["ok": false]) }
    if parts[0] == "ax" {
        if let a = scrollAreaAbove(elementAt(x, y)).0,
           let bar = attr(a, kAXVerticalScrollBarAttribute).map({ $0 as! AXUIElement }) {
            AXUIElementSetAttributeValue(bar, kAXValueAttribute as CFString, NSNumber(value: v))
            emit(["ok": true])
        }
        emit(["ok": false])
    } else {
        wheel(x, y, Int32(v))
        emit(["ok": true])
    }

default:
    FileHandle.standardError.write(Data("unknown command \(argv[1])\n".utf8))
    exit(64)
}
