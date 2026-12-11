import AppKit
import ApplicationServices
import CoreGraphics

// Native macOS adapter. Rust geometry CLI is bundled alongside this executable.
// AX coordinates are logical desktop points, with the primary screen's top
// edge as origin. AppKit screen coordinates have an inverted vertical axis.

func axValue(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
    return value
}

func axElement(_ value: CFTypeRef?) -> AXUIElement? {
    guard let value = value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
    return (value as! AXUIElement)
}

func pointOrSize(_ element: AXUIElement, _ name: String, _ type: AXValueType) -> AXValue? {
    guard let value = axValue(element, name), CFGetTypeID(value) == AXValueGetTypeID() else { return nil }
    let typed = value as! AXValue
    return AXValueGetType(typed) == type ? typed : nil
}

func frameOf(_ element: AXUIElement) -> CGRect? {
    guard let p = pointOrSize(element, kAXPositionAttribute, .cgPoint),
          let s = pointOrSize(element, kAXSizeAttribute, .cgSize) else { return nil }
    var point = CGPoint.zero
    var size = CGSize.zero
    guard AXValueGetValue(p, .cgPoint, &point), AXValueGetValue(s, .cgSize, &size),
          point.x.isFinite, point.y.isFinite, size.width.isFinite, size.height.isFinite,
          size.width > 0, size.height > 0 else { return nil }
    return CGRect(origin: point, size: size)
}

func boolAttr(_ element: AXUIElement, _ name: String) -> Bool {
    (axValue(element, name) as? NSNumber)?.boolValue ?? false
}

func settable(_ element: AXUIElement, _ name: String) -> Bool {
    var result = DarwinBoolean(false)
    return AXUIElementIsAttributeSettable(element, name as CFString, &result) == .success && result.boolValue
}

func setFrame(_ element: AXUIElement, _ rect: CGRect) -> Bool {
    guard let before = frameOf(element) else { return false }
    var point = rect.origin
    var size = rect.size
    guard let p = AXValueCreate(.cgPoint, &point), let s = AXValueCreate(.cgSize, &size) else { return false }
    // Move first, then resize and correct position once. Each AX request has
    // a short messaging timeout; never retry continuously in a tight loop.
    if abs(before.minX - rect.minX) > 1 || abs(before.minY - rect.minY) > 1 {
        guard AXUIElementSetAttributeValue(element, kAXPositionAttribute as CFString, p) == .success else { return false }
    }
    if abs(before.width - rect.width) > 1 || abs(before.height - rect.height) > 1 {
        guard AXUIElementSetAttributeValue(element, kAXSizeAttribute as CFString, s) == .success else { return false }
    }
    guard let after = frameOf(element) else { return false }
    if abs(after.minX - rect.minX) > 1 || abs(after.minY - rect.minY) > 1 {
        return AXUIElementSetAttributeValue(element, kAXPositionAttribute as CFString, p) == .success
    }
    return true
}

func closeEnough(_ a: CGRect, _ b: CGRect) -> Bool {
    abs(a.minX - b.minX) <= 2 && abs(a.minY - b.minY) <= 2 &&
        abs(a.width - b.width) <= 2 && abs(a.height - b.height) <= 2
}

func clampFrame(_ rect: CGRect, to region: CGRect) -> CGRect {
    let width = min(rect.width, region.width)
    let height = min(rect.height, region.height)
    return CGRect(x: max(region.minX, min(rect.minX, region.maxX - width)),
                  y: max(region.minY, min(rect.minY, region.maxY - height)),
                  width: width, height: height)
}

func axRect(_ rect: CGRect) -> CGRect {
    let top = NSScreen.screens.first?.frame.maxY ?? 0
    return CGRect(x: rect.minX, y: top - rect.maxY, width: rect.width, height: rect.height)
}

func screenID(_ screen: NSScreen) -> CGDirectDisplayID? {
    (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
}

enum PrototypeError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self { case .message(let value): return value }
    }
}

func regionFor(_ screen: NSScreen, physical: Double, target: Double, logicalSize: CGSize? = nil) throws -> CGRect {
    let cli = Bundle.main.url(forAuxiliaryExecutable: "focal-cli")
        ?? Bundle.main.bundleURL.appendingPathComponent("Contents/MacOS/focal-cli")
    let process = Process()
    process.executableURL = cli
    let host = [String(Int(screen.frame.width.rounded())), String(Int(screen.frame.height.rounded()))]
    if let size = logicalSize {
        process.arguments = ["--pixels"] + host + [String(Int(size.width)), String(Int(size.height))]
    } else {
        process.arguments = host + [String(physical), String(target)]
    }
    let pipe = Pipe()
    process.standardOutput = pipe
    process.standardError = FileHandle.nullDevice
    try process.run()
    let data = pipe.fileHandleForReading.readDataToEndOfFile()
    process.waitUntilExit()
    guard process.terminationStatus == 0,
          let output = String(data: data, encoding: .utf8) else {
        throw PrototypeError.message("The bundled Rust geometry helper failed.")
    }
    // The Rust CLI prints "WIDTH x HEIGHT px at (X, Y)".
    let pattern = #"^\s*(\d+) x (\d+) px at \((\d+), (\d+)\)\s*$"#
    let regex = try NSRegularExpression(pattern: pattern)
    let ns = output as NSString
    guard let match = regex.firstMatch(in: output, range: NSRange(location: 0, length: ns.length)),
          let width = Double(ns.substring(with: match.range(at: 1))),
          let height = Double(ns.substring(with: match.range(at: 2))),
          let x = Double(ns.substring(with: match.range(at: 3))),
          let y = Double(ns.substring(with: match.range(at: 4))) else {
        throw PrototypeError.message("Unexpected output from the Rust geometry helper.")
    }
    let region = CGRect(x: screen.frame.minX + x, y: screen.frame.maxY - y - height,
                        width: width, height: height)
    guard screen.visibleFrame.contains(region) else {
        throw PrototypeError.message("Workspace overlaps the menu bar or Dock. Choose a smaller target or adjust Dock settings.")
    }
    return region
}

final class SavedWindow {
    let app: NSRunningApplication
    let element: AXUIElement
    let original: CGRect
    var attempts = 0
    var lastAttempt = Date.distantPast
    var blocked = false

    init(app: NSRunningApplication, element: AXUIElement, original: CGRect) {
        self.app = app
        self.element = element
        self.original = original
    }

    var valid: Bool {
        guard !app.isTerminated else { return false }
        var pid: pid_t = 0
        return AXUIElementGetPid(element, &pid) == .success && pid == app.processIdentifier
    }
}

final class MattePanel: NSPanel {
    override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect { frameRect }
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

// Presentation-only monitor schematic. Geometry is expressed as a fraction of the display.
final class WorkspacePreview: NSView {
    var aspect: CGFloat = 16.0 / 9.0 { didSet { needsDisplay = true } }
    var fraction: CGFloat = 0 { didSet { needsDisplay = true } }
    var heightFraction: CGFloat = 0 { didSet { needsDisplay = true } }
    var diagonalLabel: String = "" { didSet { needsDisplay = true } }
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        guard aspect > 0 else { return }
        let available = bounds.insetBy(dx: 4, dy: 4)
        guard available.width > 0, available.height > 0 else { return }
        let width = min(available.width, available.height * aspect)
        let height = width / aspect
        let outer = NSRect(x: available.midX - width/2, y: available.midY - height/2, width: width, height: height)
        NSColor(red: 8/255, green: 9/255, blue: 11/255, alpha: 1).setFill()
        NSBezierPath(roundedRect: outer, xRadius: 5, yRadius: 5).fill()
        guard fraction > 0, fraction <= 1, heightFraction > 0, heightFraction <= 1 else { return }
        let inner = outer.insetBy(dx: width * (1-fraction)/2, dy: height * (1-heightFraction)/2)
        NSColor(srgbRed: 0.22, green: 0.25, blue: 0.28, alpha: 1).setFill()
        NSBezierPath(roundedRect: inner, xRadius: 1, yRadius: 1).fill()
        NSColor(red: 0, green: 220/255, blue: 233/255, alpha: 1).setStroke()
        let line = NSBezierPath(roundedRect: inner, xRadius: 1, yRadius: 1)
        line.lineWidth = 1.5
        line.stroke()
        if inner.width >= 40 && inner.height >= 24 {
            let attributes: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: 18, weight: .medium),
                .foregroundColor: NSColor.white
            ]
            let size = (diagonalLabel as NSString).size(withAttributes: attributes)
            (diagonalLabel as NSString).draw(at: NSPoint(x: inner.midX - size.width/2, y: inner.midY - size.height/2), withAttributes: attributes)
        }
    }
}

func surfaceColor(_ appearance: NSAppearance, light: UInt32, dark: UInt32) -> NSColor {
    let value = appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? dark : light
    return NSColor(srgbRed: CGFloat((value >> 16) & 255) / 255,
                   green: CGFloat((value >> 8) & 255) / 255,
                   blue: CGFloat(value & 255) / 255, alpha: 1)
}

final class FlippedDocument: NSView {
    override var isFlipped: Bool { true }
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        surfaceColor(effectiveAppearance, light: 0xF4F5F7, dark: 0x181818).setFill()
        NSBezierPath(rect: dirtyRect).fill()
    }
}

final class SettingsCard: NSView {
    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
    override func draw(_ dirtyRect: NSRect) {
        surfaceColor(effectiveAppearance, light: 0xFCFCFD, dark: 0x212121).setFill()
        let path = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 12, yRadius: 12)
        path.fill()
        surfaceColor(effectiveAppearance, light: 0xDADCE0, dark: 0x363636).setStroke()
        path.lineWidth = 1
        path.stroke()
    }
}

// Native application rows for reference. Selection does not resize or activate
// an application; focused-window workspace behavior is unchanged.
final class ApplicationRow: NSTableCellView {
    let appIcon = NSImageView()
    let nameLabel = NSTextField(labelWithString: "")
    let stateLabel = NSTextField(labelWithString: "")

    override init(frame: NSRect) {
        super.init(frame: frame)
        appIcon.imageScaling = .scaleProportionallyUpOrDown
        nameLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        nameLabel.lineBreakMode = .byTruncatingTail
        stateLabel.font = .systemFont(ofSize: 11)
        stateLabel.textColor = .secondaryLabelColor
        stateLabel.lineBreakMode = .byTruncatingTail
        let labels = NSStackView(views: [nameLabel, stateLabel])
        labels.orientation = .vertical
        labels.alignment = .leading
        labels.spacing = 2
        let row = NSStackView(views: [appIcon, labels])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = 10
        row.translatesAutoresizingMaskIntoConstraints = false
        addSubview(row)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 8),
            row.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            row.centerYAnchor.constraint(equalTo: centerYAnchor),
            appIcon.widthAnchor.constraint(equalToConstant: 30),
            appIcon.heightAnchor.constraint(equalToConstant: 30),
            nameLabel.widthAnchor.constraint(equalTo: labels.widthAnchor),
            stateLabel.widthAnchor.constraint(equalTo: labels.widthAnchor)
        ])
    }

    required init?(coder: NSCoder) { return nil }

    func configure(_ app: NSRunningApplication, active: Bool) {
        let name = app.localizedName ?? "Application"
        let state = app.isHidden ? "Hidden" : active ? "Active" : "Running"
        appIcon.image = app.icon ?? NSImage(named: NSImage.applicationIconName)
        nameLabel.stringValue = name
        stateLabel.stringValue = state
        setAccessibilityLabel("\(name), \(state)")
    }
}

final class Controller: NSObject, NSApplicationDelegate, NSWindowDelegate, NSComboBoxDelegate, NSTableViewDataSource, NSTableViewDelegate {
    private var controls: NSWindow!
    private let displays = NSPopUpButton()
    private let physical = NSComboBox()
    private let desired = NSComboBox()
    private let sizingMode = NSPopUpButton()
    private let resolution = NSComboBox()
    private var sizingGrid: NSGridView?
    private var previewValid = false
    private let physicalPresets = ["13.3", "14", "15.6", "16", "17.3", "19", "21.5", "22", "23.8", "24", "25", "27", "28", "30", "31.5", "32", "34", "38", "40", "41.5", "42", "43", "45", "48", "49", "50", "55", "57", "65", "75", "77", "83", "85", "98"]
    private let desiredPresets = ["19", "21.5", "22", "23.8", "24", "25", "27", "28", "30", "32", "34", "38", "40", "42", "43", "48", "49", "55"]
    private let matteOption = NSSwitch()
    private let status = NSTextField(wrappingLabelWithString: "Choose the 42-inch display and allow Accessibility access.")
    private let preview = NSTextField(wrappingLabelWithString: "42″ → 32″ · 76.19% of display width and height")
    private let start = NSButton(title: "Enable workspace", target: nil, action: nil)
    private let permission = NSButton(title: "Grant Accessibility access", target: nil, action: nil)
    private let diagram = WorkspacePreview()
    private var advancedPanel: NSView?
    private let advancedButton = NSButton(title: "Advanced display settings  ▸", target: nil, action: nil)
    private let appList = NSTableView()
    private let appCount = NSTextField(labelWithString: "Open applications")
    private var runningApps: [NSRunningApplication] = []
    private var appSignature: [String]?
    private let accessStatus = NSTextField(wrappingLabelWithString: "")
    private let workspaceStatus = NSTextField(labelWithString: "Workspace off")
    private var saveButton: NSButton?
    private var appListTimer: Timer?
    private let menuItem = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    private var screenIDs: [CGDirectDisplayID] = []
    private var activeID: CGDirectDisplayID?
    private var activeFrame = CGRect.zero
    private var activeRegion = CGRect.zero
    private var activeAXRegion = CGRect.zero
    private var saved: [SavedWindow] = []
    private var overlays: [MattePanel] = []
    private var matteVisible = false
    private var matteGeometryValid = true
    private var expectedMatteFrames: [CGRect] = []
    private var toggleMenuItem: NSMenuItem?
    private var matteMenuItem: NSMenuItem?
    private var statusMenuItem: NSMenuItem?
    private var sessionMatte = false
    private var restorePanel: MattePanel?
    private var timer: Timer?
    private var spaceObserver: NSObjectProtocol?
    private var displayObserver: NSObjectProtocol?
    private var activationObserver: NSObjectProtocol?
    private var busy = false
    private var running = false
    private var lastStatus = ""
    private let defaults = UserDefaults.standard
    private let appearancePicker = NSPopUpButton()

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        physical.addItems(withObjectValues: physicalPresets)
        desired.addItems(withObjectValues: desiredPresets)
        resolution.addItems(withObjectValues: ["1024 × 576", "1280 × 720", "1366 × 768", "1440 × 900", "1600 × 900", "1920 × 1080", "1920 × 1200", "2560 × 1440", "3440 × 1440", "3840 × 2160"])
        sizingMode.addItems(withTitles: ["Inches", "Logical resolution"])
        sizingMode.selectItem(at: defaults.string(forKey: "sizingMode") == "resolution" ? 1 : 0)
        sizingMode.target = self
        sizingMode.action = #selector(updatePreview)
        sizingMode.setAccessibilityLabel("Workspace sizing mode")
        resolution.setAccessibilityLabel("Workspace width and height in logical points")
        resolution.stringValue = defaults.string(forKey: "logicalResolution") ?? "1280 × 720"
        for field in [physical, desired, resolution] {
            field.isContinuous = true
            field.isEditable = true
            field.completes = false
            field.numberOfVisibleItems = 12
            field.delegate = self
        }
        physical.stringValue = defaults.string(forKey: "physical") ?? "42"
        desired.stringValue = defaults.string(forKey: "target") ?? "32"
        matteOption.state = defaults.bool(forKey: "matte") ? .on : .off
        controls = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 510, height: 370),
                            styleMask: [.titled, .closable, .miniaturizable],
                            backing: .buffered, defer: false)
        controls.title = "Focal"
        controls.isReleasedWhenClosed = false
        controls.delegate = self
        func heading(_ value: String) -> NSTextField {
            let field = NSTextField(labelWithString: value)
            field.font = .systemFont(ofSize: 17, weight: .semibold)
            return field
        }
        func column(_ views: [NSView]) -> NSStackView {
            let stack = NSStackView(views: views)
            stack.orientation = .vertical
            stack.alignment = .leading
            stack.spacing = 8
            return stack
        }
        func card(_ content: NSStackView) -> SettingsCard {
            let panel = SettingsCard()
            content.translatesAutoresizingMaskIntoConstraints = false
            panel.addSubview(content)
            NSLayoutConstraint.activate([
                content.leadingAnchor.constraint(equalTo: panel.leadingAnchor, constant: 14),
                content.trailingAnchor.constraint(equalTo: panel.trailingAnchor, constant: -14),
                content.topAnchor.constraint(equalTo: panel.topAnchor, constant: 12),
                content.bottomAnchor.constraint(equalTo: panel.bottomAnchor, constant: -12)
            ])
            return panel
        }
        let header = heading("Focal")
        let subtitle = NSTextField(labelWithString: "A screen within a screen.")
        subtitle.textColor = .secondaryLabelColor
        let logo = NSImageView(image: NSApp.applicationIconImage)
        logo.imageScaling = .scaleProportionallyUpOrDown
        logo.widthAnchor.constraint(equalToConstant: 40).isActive = true
        logo.heightAnchor.constraint(equalToConstant: 40).isActive = true
        let version = NSTextField(labelWithString: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "")
        version.font = .systemFont(ofSize: 11)
        version.textColor = .secondaryLabelColor
        let identityRow = NSStackView(views: [header, version])
        identityRow.orientation = .horizontal
        identityRow.alignment = .firstBaseline
        identityRow.spacing = 6
        let headerText = column([identityRow, subtitle])
        headerText.spacing = 2
        appearancePicker.addItems(withTitles: ["System", "Light", "Dark"])
        let savedAppearance = defaults.string(forKey: "appearance") ?? "System"
        appearancePicker.selectItem(withTitle: ["System", "Light", "Dark"].contains(savedAppearance) ? savedAppearance : "System")
        appearancePicker.target = self
        appearancePicker.action = #selector(changeAppearance)
        appearancePicker.setAccessibilityLabel("Appearance")
        let appearanceLabel = NSTextField(labelWithString: "Appearance")
        appearanceLabel.textColor = .secondaryLabelColor
        let headerSpacer = NSView()
        headerSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let brandedHeader = NSStackView(views: [logo, headerText, headerSpacer])
        brandedHeader.orientation = .horizontal
        brandedHeader.alignment = .centerY
        brandedHeader.spacing = 12
        changeAppearance()
        matteOption.setAccessibilityLabel("Black matte")
        matteOption.target = self
        matteOption.action = #selector(changeMatte)
        let matteRow = NSStackView(views: [NSTextField(labelWithString: "Black matte"), matteOption])
        matteRow.orientation = .horizontal
        matteRow.alignment = .centerY
        matteRow.spacing = 12
        let grid = NSGridView(views: [

            [NSTextField(labelWithString: "Physical display (inches)"), physical],
            [NSTextField(labelWithString: "Sizing mode"), sizingMode],
            [NSTextField(labelWithString: "Desired size (inches)"), desired],
            [NSTextField(labelWithString: "Resolution (points)"), resolution]
        ])
        sizingGrid = grid
        resolution.widthAnchor.constraint(greaterThanOrEqualToConstant: 130).isActive = true
        grid.rowSpacing = 8
        grid.columnSpacing = 12
        displays.widthAnchor.constraint(greaterThanOrEqualToConstant: 170).isActive = true
        physical.widthAnchor.constraint(greaterThanOrEqualToConstant: 90).isActive = true
        let save = NSButton(title: "Save as default", target: self, action: #selector(saveDefaults))
        let refreshApps = NSButton(title: "Refresh", target: self, action: #selector(refreshApplicationList))
        saveButton = save
        physical.setAccessibilityLabel("Physical display in inches")
        desired.setAccessibilityLabel("Desired workspace size in inches")
        displays.setAccessibilityLabel("Display")
        for button in [start, permission, save, refreshApps] { button.bezelStyle = .rounded; button.target = self }
        start.action = #selector(toggleWorkspace)
        permission.action = #selector(grantAccess)
        let workspaceHelp = NSTextField(wrappingLabelWithString: "Focused windows are confined on mouse release. Native fullscreen Spaces are excluded.")
        workspaceHelp.textColor = .secondaryLabelColor
        diagram.heightAnchor.constraint(equalToConstant: 156).isActive = true
        diagram.setAccessibilityLabel("Workspace geometry preview")
        preview.maximumNumberOfLines = 0
        preview.setContentCompressionResistancePriority(.required, for: .vertical)
        workspaceStatus.textColor = .secondaryLabelColor
        let left = column([heading("Workspace"), diagram, preview, grid, matteRow, workspaceStatus, start])
        start.controlSize = .large
        start.widthAnchor.constraint(equalTo: left.widthAnchor).isActive = true
        start.keyEquivalent = "\r"
        advancedButton.target = self
        advancedButton.action = #selector(toggleAdvanced)
        advancedButton.bezelStyle = .rounded
        let advancedHelp = NSTextField(wrappingLabelWithString: "Focal uses macOS Accessibility to move and resize ordinary windows. No screen recording or display driver is required.")
        advancedHelp.textColor = .secondaryLabelColor
        let displayRow = NSStackView(views: [NSTextField(labelWithString: "Display"), displays])
        displayRow.orientation = .horizontal
        displayRow.alignment = .centerY
        let appearanceRow = NSStackView(views: [appearanceLabel, appearancePicker])
        appearanceRow.orientation = .horizontal
        appearanceRow.alignment = .centerY
        let advancedContent = column([displayRow, appearanceRow, save, workspaceHelp, advancedHelp])
        let advanced = card(advancedContent)
        advancedPanel = advanced
        advanced.isHidden = true
        let scroll = NSScrollView()
        scroll.borderType = .noBorder
        scroll.hasVerticalScroller = true
        scroll.documentView = appList
        let appColumn = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("Application"))
        appColumn.resizingMask = .autoresizingMask
        appList.addTableColumn(appColumn)
        appList.headerView = nil
        appList.columnAutoresizingStyle = .lastColumnOnlyAutoresizingStyle
        appList.rowHeight = 46
        appList.intercellSpacing = NSSize(width: 0, height: 2)
        appList.style = .inset
        appList.allowsEmptySelection = true
        appList.allowsMultipleSelection = false
        appList.dataSource = self
        appList.delegate = self
        appList.setAccessibilityLabel("Running applications, informational")
        appCount.textColor = .secondaryLabelColor
        scroll.heightAnchor.constraint(equalToConstant: 226).isActive = true
        let appsHelp = NSTextField(wrappingLabelWithString: "Open applications are shown for reference. Workspace mode follows the focused window; manual single-window fitting is not yet available on macOS.")
        appsHelp.textColor = .secondaryLabelColor
        let right = column([heading("Applications"), appCount, scroll, refreshApps, appsHelp])
        accessStatus.font = .systemFont(ofSize: 12, weight: .medium)
        let accessSpacer = NSView()
        accessSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let accessRow = NSStackView(views: [accessStatus, accessSpacer, permission])
        accessRow.orientation = .horizontal
        accessRow.alignment = .centerY
        accessRow.spacing = 12
        let accessCard = card(column([accessRow]))
        let columns = NSStackView(views: [card(left), card(right)])
        columns.orientation = .horizontal
        columns.alignment = .top
        columns.distribution = .fillEqually
        columns.spacing = 16
        let stack = column([brandedHeader, accessCard, columns, advancedButton, advanced, status])
        stack.spacing = 10
        stack.translatesAutoresizingMaskIntoConstraints = false
        let viewport = NSScrollView()
        viewport.hasVerticalScroller = true
        viewport.autohidesScrollers = true
        viewport.drawsBackground = false
        let content = FlippedDocument()
        content.translatesAutoresizingMaskIntoConstraints = false
        viewport.documentView = content
        controls.contentView = viewport
        content.addSubview(stack)
        NSLayoutConstraint.activate([
            content.widthAnchor.constraint(equalTo: viewport.contentView.widthAnchor),
            stack.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 18),
            stack.trailingAnchor.constraint(equalTo: content.trailingAnchor, constant: -18),
            stack.topAnchor.constraint(equalTo: content.topAnchor, constant: 20),
            stack.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -16),
            columns.widthAnchor.constraint(equalTo: stack.widthAnchor),
            accessCard.widthAnchor.constraint(equalTo: stack.widthAnchor),
            accessRow.widthAnchor.constraint(equalTo: accessCard.widthAnchor, constant: -28),
            advancedHelp.widthAnchor.constraint(equalTo: advanced.widthAnchor, constant: -28),
            brandedHeader.widthAnchor.constraint(equalTo: stack.widthAnchor),
            scroll.widthAnchor.constraint(equalTo: right.widthAnchor),
            diagram.widthAnchor.constraint(equalTo: left.widthAnchor),
            advancedButton.widthAnchor.constraint(equalTo: stack.widthAnchor),
            advanced.widthAnchor.constraint(equalTo: stack.widthAnchor),
            appsHelp.widthAnchor.constraint(equalTo: right.widthAnchor),
            workspaceHelp.widthAnchor.constraint(equalTo: advancedContent.widthAnchor),
            preview.widthAnchor.constraint(equalTo: left.widthAnchor),
            status.widthAnchor.constraint(equalTo: stack.widthAnchor)
        ])
        let available = NSScreen.main?.visibleFrame.size ?? NSSize(width: 840, height: 640)
        controls.setContentSize(NSSize(width: min(840, max(620, available.width - 32)),
                                       height: min(610, max(320, available.height - 70))))
        refreshApplicationList()
        appListTimer = Timer.scheduledTimer(withTimeInterval: 1.5, repeats: true) { [weak self] _ in
            guard let self = self, self.controls.isVisible, !self.controls.isMiniaturized else { return }
            self.refreshApplicationList()
            self.refreshAccessStatus()
        }
        controls.center()
        refreshDisplays()
        displays.target = self
        displays.action = #selector(updatePreview)
        physical.target = self
        physical.action = #selector(updatePreview)
        desired.target = self
        desired.action = #selector(updatePreview)
        resolution.target = self
        resolution.action = #selector(updatePreview)
        changeAppearance()
        updatePreview()
        controls.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)

        updateMenuStatus()
        let menu = NSMenu()
        menu.autoenablesItems = false
        let stateItem = NSMenuItem(title: "Workspace off", action: nil, keyEquivalent: "")
        stateItem.isEnabled = false
        menu.addItem(stateItem)
        statusMenuItem = stateItem
        menu.addItem(.separator())
        let toggle = NSMenuItem(title: "Enable workspace", action: #selector(toggleWorkspace), keyEquivalent: "")
        toggle.target = self
        menu.addItem(toggle)
        toggleMenuItem = toggle
        let matteCommand = NSMenuItem(title: "Show matte", action: #selector(toggleMatte), keyEquivalent: "")
        matteCommand.target = self
        matteCommand.isEnabled = false
        menu.addItem(matteCommand)
        matteMenuItem = matteCommand
        for (label, action) in [("Show Focal", #selector(showControls)),
                                ("Restore workspace", #selector(restoreAll)),
                                ("Quit Focal", #selector(quit))] {
            let item = NSMenuItem(title: label, action: action, keyEquivalent: "")
            item.target = self
            menu.addItem(item)
        }
        menuItem.menu = menu
        let mainMenu = NSMenu()
        let appItem = NSMenuItem()
        mainMenu.addItem(appItem)
        let appMenu = NSMenu()
        let quitItem = NSMenuItem(title: "Quit Focal", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        let toggleCommand = NSMenuItem(title: "Toggle workspace", action: #selector(toggleWorkspace), keyEquivalent: "e")
        toggleCommand.keyEquivalentModifierMask = [.command, .shift]
        toggleCommand.target = self
        appMenu.addItem(toggleCommand)
        appMenu.addItem(quitItem)
        appItem.submenu = appMenu
        NSApp.mainMenu = mainMenu

        activationObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification, object: nil, queue: .main
        ) { [weak self] _ in
            guard let self = self, self.running else { return }
            // Avoid covering a newly focused window using a previous window's verification.
            self.setMatteVisible(false)
        }
        spaceObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.activeSpaceDidChangeNotification, object: nil, queue: .main
        ) { [weak self] _ in
            guard let self = self, self.running else { return }
            self.stop(reason: "Space changed; workspace released for safety.", reveal: false)
        }
        displayObserver = NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification, object: nil, queue: .main
        ) { [weak self] _ in
            guard let self = self else { return }
            if self.running { self.stop(reason: "Display configuration changed.", reveal: true) }
            self.refreshDisplays()
            self.updatePreview()
        }
        updateControls()
    }

    @objc func changeAppearance() {
        let choice = appearancePicker.titleOfSelectedItem ?? "System"
        let appearance: NSAppearance?
        switch choice {
        case "Light": appearance = NSAppearance(named: .aqua)
        case "Dark": appearance = NSAppearance(named: .darkAqua)
        default: appearance = nil
        }
        NSApp.appearance = appearance
        controls?.appearance = appearance
        defaults.set(choice, forKey: "appearance")
        func redraw(_ view: NSView) {
            view.needsDisplay = true
            for child in view.subviews { redraw(child) }
        }
        if let root = controls?.contentView { redraw(root) }
        appList.reloadData()
    }

    @objc func toggleAdvanced() {
        guard let panel = advancedPanel else { return }
        panel.isHidden.toggle()
        advancedButton.title = panel.isHidden ? "Advanced display settings  ▸" : "Advanced display settings  ▾"
        controls.contentView?.layoutSubtreeIfNeeded()
    }

    @objc func refreshApplicationList() {
        let active = NSWorkspace.shared.frontmostApplication?.processIdentifier
        let apps = NSWorkspace.shared.runningApplications
            .filter { $0.activationPolicy == .regular && !$0.isTerminated && $0.processIdentifier != ProcessInfo.processInfo.processIdentifier }
            .sorted {
                let order = ($0.localizedName ?? "").localizedCaseInsensitiveCompare($1.localizedName ?? "")
                return order == .orderedSame ? $0.processIdentifier < $1.processIdentifier : order == .orderedAscending
            }
        let signature = apps.map { "\($0.processIdentifier)|\($0.localizedName ?? "")|\($0.isHidden)|\($0.processIdentifier == active)" }
        guard signature != appSignature else { return }
        let index = appList.selectedRow
        let selected = runningApps.indices.contains(index) ? runningApps[index].processIdentifier : nil
        runningApps = apps
        appSignature = signature
        appCount.stringValue = "\(apps.count) open applications · auto-refresh"
        appList.reloadData()
        if let selected = selected, let row = apps.firstIndex(where: { $0.processIdentifier == selected }) {
            appList.selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false)
        } else {
            appList.deselectAll(nil)
        }
    }

    func numberOfRows(in tableView: NSTableView) -> Int { runningApps.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard runningApps.indices.contains(row) else { return nil }
        let identifier = NSUserInterfaceItemIdentifier("ApplicationRow")
        let view = tableView.makeView(withIdentifier: identifier, owner: self) as? ApplicationRow
            ?? ApplicationRow(frame: .zero)
        view.identifier = identifier
        let app = runningApps[row]
        view.configure(app, active: app.processIdentifier == NSWorkspace.shared.frontmostApplication?.processIdentifier)
        return view
    }

    private func refreshAccessStatus() {
        let trusted = AXIsProcessTrusted()
        let label = trusted ? "Accessibility access granted" : "Accessibility access required"
        if accessStatus.stringValue != label { accessStatus.stringValue = label }
        accessStatus.textColor = trusted ? .secondaryLabelColor : .systemOrange
        permission.isEnabled = !trusted
        permission.title = trusted ? "Access granted" : "Open Accessibility settings"
        start.isEnabled = running || !saved.isEmpty || (trusted && previewValid)
        toggleMenuItem?.isEnabled = start.isEnabled
    }

    private func inputText(_ field: NSComboBox) -> String {
        field.currentEditor()?.string ?? field.stringValue
    }

    private var resolutionMode: Bool { sizingMode.indexOfSelectedItem == 1 }

    private func configuredRegion(_ screen: NSScreen, verify: Bool) throws -> CGRect {
        guard let host = Double(inputText(physical)), host.isFinite, host >= 1, host <= 300 else {
            throw PrototypeError.message("Enter a valid physical display size (1–300 inches).")
        }
        let hostWidth = Int(screen.frame.width.rounded())
        let hostHeight = Int(screen.frame.height.rounded())
        let width: Int
        let height: Int
        var target = 0.0
        if resolutionMode {
            let parts = inputText(resolution).lowercased().replacingOccurrences(of: "×", with: "x").split(separator: "x", omittingEmptySubsequences: false)
            guard parts.count == 2,
                  let w = Int(parts[0].trimmingCharacters(in: .whitespacesAndNewlines)),
                  let h = Int(parts[1].trimmingCharacters(in: .whitespacesAndNewlines)) else {
                throw PrototypeError.message("Enter a resolution as width × height in logical points.")
            }
            width = w
            height = h
        } else {
            guard let inches = Double(inputText(desired)), inches.isFinite, inches >= 1, inches < host else {
                throw PrototypeError.message("Enter a target smaller than the physical display.")
            }
            target = inches
            let ratio = inches / host
            width = Int((Double(hostWidth) * ratio).rounded())
            height = Int((Double(hostHeight) * ratio).rounded())
        }
        guard width >= 64, height >= 64, width <= hostWidth, height <= hostHeight else {
            throw PrototypeError.message("Choose dimensions between 64 points and the display size.")
        }
        let region = CGRect(x: screen.frame.minX + CGFloat((hostWidth - width) / 2),
                            y: screen.frame.maxY - CGFloat((hostHeight - height) / 2 + height),
                            width: CGFloat(width), height: CGFloat(height))
        guard screen.visibleFrame.contains(region) else {
            throw PrototypeError.message("Workspace overlaps the menu bar or Dock. Choose a smaller size.")
        }
        if verify {
            let actual = try regionFor(screen, physical: host, target: target,
                                       logicalSize: resolutionMode ? region.size : nil)
            guard actual == region else { throw PrototypeError.message("Geometry preview and helper disagree. Workspace not enabled.") }
        }
        return region
    }

    private func persistSettings(_ id: CGDirectDisplayID) {
        defaults.set(inputText(physical), forKey: "physical")
        defaults.set(inputText(desired), forKey: "target")
        defaults.set(resolutionMode ? "resolution" : "inches", forKey: "sizingMode")
        defaults.set(inputText(resolution), forKey: "logicalResolution")
        defaults.set(id, forKey: "display")
        defaults.set(matteOption.state == .on, forKey: "matte")
    }

    @objc func saveDefaults() {
        guard !running, saved.isEmpty, let screen = chosenScreen(), let id = screenID(screen) else {
            report("Select a display and enter valid dimensions."); return
        }
        do {
            _ = try configuredRegion(screen, verify: true)
            persistSettings(id)
            report("Default saved on this Mac for this user.")
        } catch { report(error.localizedDescription) }
    }

    private func refreshDisplays() {
        let old = chosenScreen().flatMap(screenID) ?? defaults.object(forKey: "display") as? UInt32
        displays.removeAllItems()
        screenIDs.removeAll()
        for screen in NSScreen.screens {
            guard let id = screenID(screen) else { continue }
            screenIDs.append(id)
            let label = "\(screen.localizedName) · \(Int(screen.frame.width)) × \(Int(screen.frame.height)) pt"
            displays.addItem(withTitle: label)
        }
        if let old = old, let index = screenIDs.firstIndex(of: old) {
            displays.selectItem(at: index)
        } else if let index = NSScreen.screens.firstIndex(where: { $0.frame.width >= 1920 && $0.localizedName != "Built-in Retina Display" }) {
            if let id = screenID(NSScreen.screens[index]), let row = screenIDs.firstIndex(of: id) { displays.selectItem(at: row) }
        }
    }

    private func chosenScreen() -> NSScreen? {
        let i = displays.indexOfSelectedItem
        guard i >= 0, i < screenIDs.count else { return nil }
        return NSScreen.screens.first { screenID($0) == screenIDs[i] }
    }

    private func report(_ value: String) {
        if lastStatus != value { lastStatus = value; status.stringValue = value }
    }

    private func updateControls() {
        let locked = running || !saved.isEmpty
        start.title = running ? "Restore workspace" : !saved.isEmpty ? "Retry restore" : "Enable workspace"
        toggleMenuItem?.title = start.title
        updateMenuStatus()
        workspaceStatus.stringValue = running ? "Workspace on" : saved.isEmpty ? "Workspace off" : "Restoration pending"
        saveButton?.isEnabled = !locked
        refreshAccessStatus()
        displays.isEnabled = !locked
        physical.isEnabled = !locked
        sizingMode.isEnabled = !locked
        desired.isEnabled = !locked && !resolutionMode
        resolution.isEnabled = !locked && resolutionMode
        matteOption.isEnabled = running || !locked
        updateMatteStatus()
    }

    func controlTextDidChange(_ notification: Notification) {
        updatePreview()
    }

    func comboBoxSelectionDidChange(_ notification: Notification) {
        guard let field = notification.object as? NSComboBox else { return }
        if let value = field.objectValueOfSelectedItem as? String {
            field.stringValue = value
        }
        DispatchQueue.main.async { [weak self] in self?.updatePreview() }
    }

    @objc func updatePreview() {
        if running { return }
        sizingGrid?.row(at: 2).isHidden = resolutionMode
        sizingGrid?.row(at: 3).isHidden = !resolutionMode
        desired.isEnabled = saved.isEmpty && !resolutionMode
        resolution.isEnabled = saved.isEmpty && resolutionMode
        defer {
            diagram.needsDisplay = true
            preview.invalidateIntrinsicContentSize()
            controls.contentView?.needsLayout = true
            refreshAccessStatus()
        }
        do {
            guard let screen = chosenScreen(), let host = Double(inputText(physical)) else {
                throw PrototypeError.message("Select a display and enter its physical size.")
            }
            let region = try configuredRegion(screen, verify: false)
            let xRatio = region.width / screen.frame.width
            let yRatio = region.height / screen.frame.height
            let aspect = Double(screen.frame.width / screen.frame.height)
            let hostHeightCM = host * 2.54 / sqrt(1 + aspect * aspect)
            let widthCM = hostHeightCM * aspect * Double(xRatio)
            let heightCM = hostHeightCM * Double(yRatio)
            let diagonal = hypot(widthCM, heightCM) / 2.54
            diagram.aspect = screen.frame.width / screen.frame.height
            diagram.fraction = xRatio
            diagram.heightFraction = yRatio
            diagram.diagonalLabel = String(format: "%.1f″", diagonal).replacingOccurrences(of: ".0″", with: "″")
            let pixels = screenID(screen).map { id -> String in
                let pw = Int((CGFloat(CGDisplayPixelsWide(id)) * xRatio).rounded())
                let ph = Int((CGFloat(CGDisplayPixelsHigh(id)) * yRatio).rounded())
                return "\n≈ \(pw) × \(ph) display pixels (reported mode)"
            } ?? ""
            preview.stringValue = screen.localizedName + "\n" + String(format: "%.1f × %.1f cm · %.1f%% of display area", widthCM, heightCM, Double(xRatio * yRatio) * 100) + "\n\(Int(region.width)) × \(Int(region.height)) logical points" + pixels
            previewValid = true
        } catch {
            diagram.fraction = 0
            diagram.heightFraction = 0
            preview.stringValue = error.localizedDescription
            previewValid = false
        }
    }

    @objc func grantAccess() {
        refreshAccessStatus()
        if AXIsProcessTrusted() {
            report("Accessibility access is available.")
            return
        }
        // Open settings only on explicit request; do not trigger repeated OS prompts.
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            _ = NSWorkspace.shared.open(url)
        }
        report("Enable the current Focal app in Accessibility. If already enabled, remove and re-add its entry, then relaunch.")
    }

    @objc func showControls() {
        refreshApplicationList()
        refreshAccessStatus()
        updatePreview()
        controls.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    @objc func quit() { NSApp.terminate(nil) }

    private func updateMenuStatus() {
        let description = running ? "Focal: workspace active" : saved.isEmpty ? "Focal: workspace off" : "Focal: restoration pending"
        if let button = menuItem.button {
            button.image = NSImage(systemSymbolName: running ? "rectangle.inset.filled" : "rectangle", accessibilityDescription: description)
            button.image?.isTemplate = true
            button.title = button.image == nil ? (running ? "▣" : "□") : ""
            button.toolTip = description
            button.setAccessibilityLabel(description)
        }
    }

    @objc func toggleWorkspace() {
        if running || !saved.isEmpty { restoreAll() } else { enable() }
    }

    @objc func enable() {
        guard !running, saved.isEmpty else { return }
        guard AXIsProcessTrusted() else {
            refreshAccessStatus()
            report("Accessibility access is required. Use Open Accessibility settings.")
            return
        }
        guard let screen = chosenScreen(), let id = screenID(screen) else {
            report("Select a display and enter valid dimensions."); return
        }
        do {
            let region = try configuredRegion(screen, verify: true)
            activeID = id
            activeFrame = screen.frame
            activeRegion = region
            activeAXRegion = axRect(region)
            running = true
            persistSettings(id)
            sessionMatte = matteOption.state == .on
            if sessionMatte { createMatte(screen.frame, region) }
            createRestore(screen.frame, region)
            timer = Timer.scheduledTimer(withTimeInterval: 0.30, repeats: true) { [weak self] _ in self?.tick() }
            updateControls()
            controls.orderOut(nil)
            report(restorePanel == nil ? "Workspace active. Use the menu bar to restore." : "Workspace active. Click Restore or use the menu bar.")
        } catch { report(error.localizedDescription) }
    }

    private func panel(_ frame: CGRect, clickThrough: Bool) -> MattePanel {
        let panel = MattePanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel],
                               backing: .buffered, defer: false)
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.collectionBehavior = [.stationary, .ignoresCycle]
        panel.backgroundColor = NSColor(red: 8/255, green: 9/255, blue: 11/255, alpha: 1)
        panel.isOpaque = true
        panel.hasShadow = false
        panel.ignoresMouseEvents = clickThrough
        panel.setFrame(frame, display: false)
        return panel
    }

    private func createMatte(_ host: CGRect, _ region: CGRect) {
        expectedMatteFrames = [
            CGRect(x: host.minX, y: region.maxY, width: host.width, height: host.maxY - region.maxY),
            CGRect(x: host.minX, y: host.minY, width: host.width, height: region.minY - host.minY),
            CGRect(x: host.minX, y: region.minY, width: region.minX - host.minX, height: region.height),
            CGRect(x: region.maxX, y: region.minY, width: host.maxX - region.maxX, height: region.height)
        ].filter { $0.width > 0 && $0.height > 0 }
        for frame in expectedMatteFrames { overlays.append(panel(frame, clickThrough: true)) }
        matteGeometryValid = validateMatteFrames()
    }

    private func validateMatteFrames() -> Bool {
        guard !overlays.isEmpty, overlays.count == expectedMatteFrames.count else { return false }
        return zip(overlays, expectedMatteFrames).allSatisfy { pair in
            let actual = pair.0.frame
            let overlap = actual.intersection(activeRegion)
            return actual == pair.1 && activeFrame.contains(actual) &&
                (overlap.isNull || overlap.width <= 0 || overlap.height <= 0)
        }
    }

    // Live matte changes are session-only. The saved activation preference
    // remains intact until the owner saves or enables a new workspace.
    @objc func changeMatte() {
        guard running else { return }
        sessionMatte = matteOption.state == .on
        if sessionMatte {
            if !matteGeometryValid {
                for overlay in overlays { overlay.close() }
                overlays.removeAll()
                expectedMatteFrames.removeAll()
            }
            if overlays.isEmpty { createMatte(activeFrame, activeRegion) }
            // The next verified focused-window frame may show the matte.
        } else {
            setMatteVisible(false)
        }
        updateMatteStatus()
    }

    @objc func toggleMatte() {
        guard running else { return }
        matteOption.state = sessionMatte ? .off : .on
        changeMatte()
    }

    private func updateMatteStatus() {
        matteMenuItem?.isEnabled = running
        matteMenuItem?.title = sessionMatte ? "Hide matte" : "Show matte"
        let label = !running ? (saved.isEmpty ? "Workspace off" : "Restoration pending")
            : !sessionMatte ? "Workspace on · matte off"
            : !matteGeometryValid ? "Workspace on · matte geometry blocked"
            : matteVisible ? "Workspace on · matte visible" : "Workspace on · matte paused"
        if workspaceStatus.stringValue != label { workspaceStatus.stringValue = label }
        if statusMenuItem?.title != label { statusMenuItem?.title = label }
        menuItem.button?.toolTip = "Focal: " + label
    }

    private func setMatteVisible(_ requested: Bool) {
        if requested && sessionMatte && matteGeometryValid {
            matteGeometryValid = validateMatteFrames()
        }
        let visible = requested && sessionMatte && matteGeometryValid
        if visible != matteVisible {
            if visible {
                for overlay in overlays { overlay.orderFrontRegardless() }
                matteGeometryValid = validateMatteFrames()
                if !matteGeometryValid {
                    for overlay in overlays { overlay.orderOut(nil) }
                }
            } else {
                for overlay in overlays { overlay.orderOut(nil) }
            }
            matteVisible = visible && matteGeometryValid
        }
        updateMatteStatus()
    }

    private func createRestore(_ host: CGRect, _ region: CGRect) {
        let w: CGFloat = 88
        let h: CGFloat = 30
        let margin: CGFloat = 8
        // Avoid the system menu bar: prefer the lower matte margin.
        let visible = chosenScreen()?.visibleFrame ?? host
        let candidates = [
            CGRect(x: visible.maxX - w - margin, y: visible.minY + margin, width: w, height: h),
            CGRect(x: visible.minX + margin, y: visible.minY + margin, width: w, height: h),
            CGRect(x: visible.maxX - w - margin, y: visible.maxY - h - margin, width: w, height: h),
            CGRect(x: visible.minX + margin, y: visible.maxY - h - margin, width: w, height: h)
        ]
        // No floating button over the workspace: the status menu remains available.
        guard let frame = candidates.first(where: { visible.contains($0) && !$0.intersects(region) }) else { return }
        let popup = panel(frame, clickThrough: false)
        popup.level = .statusBar
        let button = NSButton(title: "Restore", target: self, action: #selector(restoreAll))
        button.bezelStyle = .rounded
        button.frame = CGRect(x: 0, y: 0, width: w, height: h)
        popup.contentView = NSView(frame: CGRect(x: 0, y: 0, width: w, height: h))
        popup.contentView?.addSubview(button)
        guard popup.frame == frame else { popup.close(); return }
        popup.orderFrontRegardless()
        if popup.frame != frame { popup.close(); return }
        restorePanel = popup
    }

    private func tick() {
        guard running, !busy else { return }
        busy = true
        defer { busy = false }
        guard AXIsProcessTrusted(), let id = activeID,
              let screen = NSScreen.screens.first(where: { screenID($0) == id }),
              screen.frame == activeFrame, screen.visibleFrame.contains(activeRegion),
              axRect(activeRegion) == activeAXRegion else {
            stop(reason: "Permission or display geometry changed.", reveal: true); return
        }
        if let panel = restorePanel, !panel.isVisible { panel.orderFrontRegardless() }
        // Avoid interfering with dragging, resizing, or clicks.
        guard NSEvent.pressedMouseButtons == 0 else { setMatteVisible(false); return }
        guard let app = NSWorkspace.shared.frontmostApplication,
              app.processIdentifier != ProcessInfo.processInfo.processIdentifier,
              app.activationPolicy == .regular, !app.isTerminated else { setMatteVisible(false); return }
        let root = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(root, 0.15)
        guard let element = axElement(axValue(root, kAXFocusedWindowAttribute)) else { setMatteVisible(false); return }
        AXUIElementSetMessagingTimeout(element, 0.15)
        guard (axValue(element, kAXRoleAttribute) as? String) == kAXWindowRole,
              (axValue(element, kAXSubroleAttribute) as? String) == kAXStandardWindowSubrole,
              !boolAttr(element, kAXMinimizedAttribute),
              !boolAttr(element, "AXFullScreen"),
              let current = frameOf(element) else { setMatteVisible(false); return }
        // Restrict changes to the chosen display, based on the window center.
        let center = CGPoint(x: current.midX, y: current.midY)
        guard axRect(screen.frame).contains(center) else { setMatteVisible(false); return }
        saved.removeAll { $0.app.isTerminated }
        // Fit with a six-point clearance; verify at least three points remain.
        let fitRegion = activeAXRegion.insetBy(dx: sessionMatte ? 12 : 6, dy: sessionMatte ? 12 : 6)
        let safeRegion = activeAXRegion.insetBy(dx: sessionMatte ? 8 : 3, dy: sessionMatte ? 8 : 3)
        guard activeAXRegion.width > 24, activeAXRegion.height > 24 else {
            setMatteVisible(false); report("Workspace is too small to fit safely."); return
        }
        let next = clampFrame(current, to: fitRegion)
        if safeRegion.contains(current) {
            if let entry = saved.first(where: { CFEqual($0.element, element) && $0.app.processIdentifier == app.processIdentifier }) {
                entry.attempts = 0
                entry.blocked = false
            }
            setMatteVisible(true)
            report(matteGeometryValid || !sessionMatte ? "Workspace active · \(saved.count) tracked window(s)." : "Matte blocked: actual overlay bounds differ from the workspace.")
            return
        }
        setMatteVisible(false)
        let needsMove = abs(current.minX - next.minX) > 1 || abs(current.minY - next.minY) > 1
        let needsResize = abs(current.width - next.width) > 1 || abs(current.height - next.height) > 1
        guard (!needsMove || settable(element, kAXPositionAttribute)),
              (!needsResize || settable(element, kAXSizeAttribute)) else {
            report("Window cannot be moved or resized as needed; matte paused."); return
        }
        let entry: SavedWindow
        if let existing = saved.first(where: { $0.app.processIdentifier == app.processIdentifier && CFEqual($0.element, element) }) {
            entry = existing
        } else {
            guard saved.count < 64 else { report("64-window safety limit reached."); return }
            entry = SavedWindow(app: app, element: element, original: current)
            saved.append(entry)
        }
        guard entry.valid, !entry.blocked, Date().timeIntervalSince(entry.lastAttempt) >= 0.7 else {
            if entry.blocked { report("Window cannot fit safely; matte paused. Restore remains available.") }
            return
        }
        entry.lastAttempt = Date()
        entry.attempts += 1
        _ = setFrame(element, next)
        // AX setters can succeed even when a minimum size prevents fitting.
        if let actual = frameOf(element), safeRegion.contains(actual) {
            entry.attempts = 0
            entry.blocked = false
            setMatteVisible(true)
            report(matteGeometryValid || !sessionMatte ? "Workspace active · \(saved.count) tracked window(s)." : "Matte blocked: actual overlay bounds differ from the workspace.")
        } else {
            if entry.attempts >= 3 { entry.blocked = true }
            report("Window does not fit safely; matte paused. Restore remains available.")
        }
    }

    @objc func restoreAll() { stop(reason: "Workspace off.", reveal: true) }

    private func stop(reason: String, reveal: Bool) {
        running = false
        timer?.invalidate()
        timer = nil
        restorePanel?.close()
        restorePanel = nil
        for overlay in overlays { overlay.close() }
        overlays.removeAll()
        expectedMatteFrames.removeAll()
        matteGeometryValid = true
        matteVisible = false
        sessionMatte = false
        matteOption.state = defaults.bool(forKey: "matte") ? .on : .off
        activeID = nil
        var failed: [SavedWindow] = []
        for entry in saved {
            if entry.app.isTerminated { continue }
            // Discard only confirmed closed AX elements. Timeouts and permission
            // failures must keep the original frame for a later retry.
            var role: CFTypeRef?
            let roleResult = AXUIElementCopyAttributeValue(entry.element, kAXRoleAttribute as CFString, &role)
            if roleResult == .invalidUIElement { continue }
            guard entry.valid, let frame = frameOf(entry.element) else {
                failed.append(entry); continue
            }
            if closeEnough(frame, entry.original) { continue }
            if !setFrame(entry.element, entry.original) ||
                !(frameOf(entry.element).map { closeEnough($0, entry.original) } ?? false) {
                failed.append(entry)
            }
        }
        saved = failed
        updateControls()
        if failed.isEmpty { report(reason) }
        else { report("\(reason) \(failed.count) window(s) still need restoration. Click Retry restore.") }
        updatePreview()
        if reveal { showControls() }
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        stop(reason: "Workspace off.", reveal: false)
        if !saved.isEmpty { showControls(); return false }
        sender.orderOut(nil)
        return false
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        stop(reason: "Workspace off.", reveal: false)
        if saved.isEmpty { return .terminateNow }
        showControls()
        let alert = NSAlert()
        alert.messageText = "Some windows could not be restored."
        alert.informativeText = "Retry Restore, or quit and leave those windows in their current positions."
        alert.addButton(withTitle: "Cancel")
        alert.addButton(withTitle: "Quit anyway")
        return alert.runModal() == .alertSecondButtonReturn ? .terminateNow : .terminateCancel
    }
}

let app = NSApplication.shared
let controller = Controller()
app.delegate = controller
app.run()
