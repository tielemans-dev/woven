import AppKit
import Foundation

let points = (width: UInt32(1440), height: UInt32(900))
let scale = UInt32(2)

func fail(_ message: String) -> Never {
  FileHandle.standardError.write("stage-display: \(message)\n".data(using: .utf8)!)
  exit(1)
}

func privateClass(_ name: String) -> NSObject.Type {
  guard let found = NSClassFromString(name) as? NSObject.Type else {
    fail("this macOS has no \(name)")
  }
  return found
}

guard let send = dlsym(UnsafeMutableRawPointer(bitPattern: -2), "objc_msgSend") else {
  fail("objc_msgSend is missing")
}

typealias Alloc = @convention(c) (AnyClass, Selector) -> Unmanaged<AnyObject>
typealias InitWith = @convention(c) (AnyObject, Selector, AnyObject) -> Unmanaged<AnyObject>?
typealias InitMode = @convention(c) (AnyObject, Selector, UInt32, UInt32, Double) -> Unmanaged<
  AnyObject
>?
typealias Apply = @convention(c) (AnyObject, Selector, AnyObject) -> Bool

func made(_ kind: AnyClass) -> AnyObject {
  unsafeBitCast(send, to: Alloc.self)(kind, NSSelectorFromString("alloc")).takeUnretainedValue()
}

func mode(_ width: UInt32, _ height: UInt32) -> AnyObject {
  let initMode = unsafeBitCast(send, to: InitMode.self)
  let selector = NSSelectorFromString("initWithWidth:height:refreshRate:")
  guard
    let mode = initMode(made(privateClass("CGVirtualDisplayMode")), selector, width, height, 60)
  else {
    fail("CGVirtualDisplayMode refused \(width)x\(height)")
  }
  return mode.takeUnretainedValue()
}

func screen(of display: UInt32) -> NSScreen? {
  NSScreen.screens.first {
    ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value
      == display
  }
}

let app = NSApplication.shared
app.setActivationPolicy(.prohibited)

let descriptor = privateClass("CGVirtualDisplayDescriptor").init()
descriptor.setValue(DispatchQueue.main, forKey: "queue")
descriptor.setValue("Woven Stage", forKey: "name")
descriptor.setValue(points.width * scale, forKey: "maxPixelsWide")
descriptor.setValue(points.height * scale, forKey: "maxPixelsHigh")
descriptor.setValue(
  NSValue(size: NSSize(width: Double(points.width) * 0.2117, height: Double(points.height) * 0.2117)),
  forKey: "sizeInMillimeters")
descriptor.setValue(0xb0c, forKey: "vendorID")
descriptor.setValue(0x5747, forKey: "productID")
// Fixed serial: macOS ColorSync registers a permanent device per (vendor, product, serial),
// so a per-run value (e.g. the PID) leaks a new profile on every invocation.
descriptor.setValue(UInt32(1), forKey: "serialNum")

let initDisplay = unsafeBitCast(send, to: InitWith.self)
guard
  let display = initDisplay(
    made(privateClass("CGVirtualDisplay")), NSSelectorFromString("initWithDescriptor:"),
    descriptor)?.takeUnretainedValue()
else {
  fail("CoreGraphics refused the virtual display")
}
guard let displayID = (display.value(forKey: "displayID") as? NSNumber)?.uint32Value,
  displayID != 0
else {
  fail("the virtual display has no id")
}

let settings = privateClass("CGVirtualDisplaySettings").init()
settings.setValue(1, forKey: "hiDPI")
settings.setValue(
  [mode(points.width, points.height), mode(points.width * scale, points.height * scale)],
  forKey: "modes")
let apply = unsafeBitCast(send, to: Apply.self)
guard apply(display, NSSelectorFromString("applySettings:"), settings) else {
  fail("CoreGraphics refused the stage's HiDPI settings")
}

var waited = 0
Timer.scheduledTimer(withTimeInterval: 0.05, repeats: true) { timer in
  waited += 1
  if let stage = screen(of: displayID),
    stage.backingScaleFactor == CGFloat(scale),
    stage.frame.width == CGFloat(points.width)
  {
    timer.invalidate()
    let frame = stage.frame
    FileHandle.standardError.write(
      "stage-display: display \(displayID) at \(Int(frame.minX)) \(Int(frame.minY)) \(Int(frame.width))x\(Int(frame.height)) @\(Int(stage.backingScaleFactor))x\n"
        .data(using: .utf8)!)
    print("STAGE_DISPLAY_ID=\(displayID)")
    fflush(stdout)
    return
  }
  if waited > 200 {
    let seen = screen(of: displayID).map {
      "\(Int($0.frame.width))x\(Int($0.frame.height)) @\($0.backingScaleFactor)x"
    }
    fail("AppKit never showed display \(displayID) at 1440x900 @2x (saw \(seen ?? "no screen"))")
  }
}

let endings = [SIGTERM, SIGINT, SIGHUP].map { caught in
  signal(caught, SIG_IGN)
  let source = DispatchSource.makeSignalSource(signal: caught, queue: .main)
  source.setEventHandler { exit(0) }
  source.resume()
  return source
}

Thread.detachNewThread {
  while FileHandle.standardInput.availableData.count > 0 {}
  DispatchQueue.main.async { exit(0) }
}

withExtendedLifetime((display, endings)) {
  app.run()
}
