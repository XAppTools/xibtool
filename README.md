# xibtool

XAppStudio uses this standalone Rust compiler to build Interface Builder resources.

## Build and run

Use stable Rust. From the XAppStudio root, run `pwsh -File ./setup-xibtool.ps1`.
To build and test from the crate directory or the extracted source package,
run `cargo build --locked --release` and `cargo test --locked`.

```text
xibtool --compile Panel.nib Panel.xib --minimum-deployment-target 16.0 --module Demo
xibtool --compile Launch.storyboardc Launch.storyboard --minimum-deployment-target 16.0 --module Demo
xibtool --compilation-directory Build/Base.lproj Base.lproj/Main.storyboard --module Demo
xibtool --compilation-directory Build/Base.lproj Base.lproj/Details.storyboard --module Demo
xibtool --link App Build/Base.lproj/Main.storyboardc Build/Base.lproj/Details.storyboardc
xibtool Main.storyboard --generate-strings-file Main.strings --module Demo
```

Choose a new output path. Options can precede or follow the input. Supply
`--module` for Swift classes that inherit the target module. Use
`--minimum-deployment-target` to select the layout rules. The compiler
targets iOS 15 and later. Use `--warnings` to see additional diagnostics.

Use one action per invocation. To verify a document without writing a
resource, specify diagnostic flags without an action. Use `--compilation-directory` to derive
the output name from one input. Pass the localization directory explicitly.
Use `--link` to publish flat storyboard packages together. The linker
checks the index, controller NIB names and archive headers, tables and references. It resolves
references in the same localization, then Base.lproj, then the resource
root. Include the target storyboard even if the source refers only to
its initial controller. UIKit resolves references with a bundle ID at
runtime. The linker preserves the compiled files and rejects collisions.

Use `--generate-strings-file` to export the keys that the compiled
Base localization uses. The UTF-8 output contains one entry per key.
Text views that share a short string can share the first translation key.
For build logs, use `--output-format human-readable-text` with `--errors`,
`--warnings` and `--notices`. The iOS platforms are `iphoneos` and
`iphonesimulator`.

## macOS AppKit XIB files

Select `--platform macosx` or use a document with
`targetRuntime="MacOSX.Cocoa"`. If you supply a target device, use `mac`.

```text
xibtool --platform macosx --compile MainMenu.nib MainMenu.xib --module Demo
xibtool --platform macosx --generate-strings-file MainMenu.strings MainMenu.xib
```

The AppKit compiler writes a binary NSKeyedArchiver NIB for these objects:

- File's Owner, First Responder and Application placeholders.
- Custom objects and their outlet and action connections.
- Main, Apple, Services, Window, Help, Font and Recent Documents menus,
  nested menus, separators, keyed titles,
  keyboard equivalents and modifier masks.
- Menu title localization, imported translations and companion strings.
- NSWindow and NSPanel templates with content views, window styles,
  visibility, all four position struts, custom classes, animation behavior,
  subtitles, identifiers and frame autosave names.
- NSView, centered push buttons with supported bezel styles, regular-square
  checkboxes, radio buttons, toggle buttons, and their cells. Push buttons
  accept proportionallyDown image scaling. Regular-square bevel buttons can
  scale images up or down and highlight their contents.
- Text fields with text, placeholders, editability, named fonts and the system,
  smallSystem, miniSystem, systemBold, label, menu, message and titleBar fonts.
  Control colors can use the supported explicit color spaces and System names.
- Determinate progress bars and indeterminate progress indicators with
  regular or small control sizes and numeric ranges.
- Standard NSViewController objects with a connected NSView in XIB files.
  Custom button, text-field, view-controller and window-controller classes
  retain the class substitution metadata.
- Secure text and search fields with standard cells and input attributes.
- Continuous linear sliders and steppers, switches, explicit date values,
  segmented controls with text labels, popup buttons with menus, combo
  boxes with string items, and color wells with explicit sRGB, Display P3,
  grayscale or named System colors.
- Image controls with declared named resources, standard cell styles,
  alignment and first responder settings,
  empty path controls, visual effect views, split views with holding priorities,
  primary boxes, top-, bottom- and side-tab views, and tab views without visible tabs.
- Borderless, line-border and bezel scroll views with supported horizontal,
  vertical, both or absent scrollers at their reference initial positions.
  Scrollers can hide automatically.
- Empty stacks, vertical leading-aligned stacks and horizontal top- or center-aligned
  stacks support fill, equal fill,
  proportional fill, equal spacing or equal centering. Standard and explicit
  per-view visibility priorities are supported. Flat stacks accept custom
  spacing arrays and retain the default spacing map observed in Apple NIBs.
- Cell-based table and outline views, table cell views, and multicolumn
  view-based table and outline views with reusable cell prototypes. Each reusable
  cell has
  an embedded modern NIBArchive.
- Flow-layout collection views with horizontal or vertical scrolling,
  section insets, supplementary view sizes, selection settings and collection view items.
- Text views with attributed text runs, supported fonts and colors, center or
  left paragraph alignment, underline, strikethrough and kerning.
- Window toolbars with regular custom items and flexible space items.
- Safe-area and layout-margins guides, layout guide constraints, and accessibility
  description, help and identifier connectors. Interface Builder canvas guides
  are validated as design-only metadata.
- Custom NSView objects, view identifiers, tooltips and runtime attributes
  with string, Boolean, number, point, size, rectangle, range and color values.
- Standalone NSWindowController template graphs. A window controller without
  a content view controller has the same Apple reference limitation:
  NSWindowController does not load a window until a content view controller
  is supplied.
- View hierarchies, autoresizing, explicit layout priorities and constraints
  between supported views. Use File's Owner and outlets to connect a window
  to its NSWindowController and a view to its NSViewController.
- Explicit `<outletCollection>` connections using ordered NSArray replacement
  or NSMutableArray append. This XIB input extension uses the native
  NSNibOutletCollectionConnector archive graph. Apple ibtool rejects this
  XML element for AppKit. Each destination must belong to the same NIB.
  NSSet and inconsistent collection settings are rejected.
- Cocoa bindings with typed string, Boolean, integer, real and nested dictionary options. A chained binding can refer to an earlier binding on the same object. NSObjectController, NSArrayController and the shared NSUserDefaultsController are supported binding destinations.

The graph fields follow the keyed MainMenu archives published by
[LibreOffice](https://github.com/LibreOffice/core/blob/libreoffice-24.8.0.3/vcl/osx/res/MainMenu.nib/keyedobjects.nib)
and [Angband](https://github.com/angband/angband/blob/master/src/cocoa/en.lproj/MainMenu.nib).
The paired source and keyed archive files in TextMate's git.tmbundle for
[CompareBranches](https://github.com/textmate/git.tmbundle/tree/master/Support/nibs/CompareBranches.nib)
and [RevisionSelector](https://github.com/textmate/git.tmbundle/tree/master/Support/nibs/RevisionSelector.nib)
establish desktop view, control, window, layout and constraint fields.
The private macOS AppKit controls workflow captures the corresponding Apple
NIBArchive graphs with Xcode 26.6. The embedded color profiles come from
[Compact ICC Profiles](https://github.com/saucecontrol/Compact-ICC-Profiles)
under CC0 1.0:

- sRGB-v4.icc, Git blob d9f3c055bd4d7573124090569e1b9533932214eb.
- DisplayP3-v4.icc, Git blob 4ee40fb5eeb6dfde851c989ecc7c3ebd496ba9fc.
- sGrey-v4.icc, Git blob 2187b6786aa7c6a6744aad62599eb70b46118352.

A separate local comparison compiles
the supported fixtures with both compilers and compares AppKit runtime
properties.
The offline tests decode the object graph. They check owner identity,
connections, menus, modifiers, localization, window geometry, controls,
layout attributes and constraint references. They do not measure Apple byte
equality or runtime loading. Swift custom-class resolution and AppKit session
loading require validation with the AppKit runtime.

Run the macOS validation script with Xcode selected and an active desktop
session to compare fresh Apple and local archives using NSNib.

```sh
cargo build --locked --offline
sh tests/appkit-reference.sh target/debug/xibtool
```

## macOS AppKit storyboards

Compile source AppKit storyboards and link the flat compiled packages.

```text
xibtool --platform macosx --module Demo --minimum-deployment-target 13.0 --compile Main.storyboardc Main.storyboard
xibtool --platform macosx --link Resources Main.storyboardc Details.storyboardc
```

The compiler emits modern NIBArchive scenes and an index for application
menus, window controllers, standalone view controllers, tab and split
controller relationships, named and initial controllers, and referenced
storyboards. It also emits supported show, modal, sheet, popover and custom
segue templates with optional identifiers, button triggers, and controller-to-view outlets. The linker
checks referenced packages and controller identifiers before publication.
The private macOS comparison instantiates named and standalone controllers,
performs a custom segue, checks the button trigger, connects a controller
outlet, and loads an external controller with both Apple and local archives.
Controller nesting and specialized presentation options require their own
reference formats and runtime checks.

Additional window behaviors, controller relationships outside supported
storyboards, other button and cell styles, explicit color spaces beyond sRGB,
Display P3 and gamma 2.2 gray, and other system font variants require their own
reference formats. Left and right tab view content insets follow Apple references.
Author the side-tab frame at a sufficient size for its labels. Automatic
enlargement of undersized side tabs depends on Apple font metrics and is
unavailable. Scroll content offsets outside the supported initial
positions, custom stack spacing, other
collection layouts, custom runtime layout guides,
specialized binding controllers and additional text and runtime attribute types
remain unsupported. Some Apple inputs silently discard properties. The compiler
rejects unverified objects and properties before publishing any output.
Cocoa Touch compiler modes apply to iOS only.

## iOS 26 and 27

Use the deployment target for your app. For Xcode 27 commands, the
compiler accepts the local Cocoa Touch mode described in the
[Xcode 27 release notes](https://developer.apple.com/documentation/xcode-release-notes/xcode-27-release-notes).
Both `toolchain` and `simulator` select local archive encodings. Neither
starts a simulator. Only flattened output is supported. For documents
with `toolsVersion`, the default for target 26 uses the object classes
to choose between the two layouts. Target 27 uses the toolchain layout.
This approximates the observed Apple builds. An explicit mode takes
precedence. Minimal documents without `toolsVersion` keep the original
layout unless you select a mode.

```text
xibtool --minimum-deployment-target 26.0 --module Demo --compilation-directory Build/Base.lproj --companion-strings-file it:Italian.strings Main.storyboard
xibtool --minimum-deployment-target 27.0 --cocoatouch-compiler-mode toolchain --flatten YES --module Demo --compile Panel.nib Panel.xib
xibtool --localizable-strings --output-format xml1 --module Demo Panel.xib
xibtool --warnings --errors --output-format binary1 Panel.xib
```

Use `--import-strings-file Italian.strings` with `--compile` to apply
translations directly. Use UTF-8, UTF-16 with a byte order mark, or a
string dictionary in an XML or binary plist. Missing keys retain the
source text.

Use `--reference-external-strings-file` to emit localization references
outside Base.lproj. For companion files, put the output in Base.lproj.
Repeat `--companion-strings-file` once per locale. The compiler copies
each file to the sibling locale directory and uses the output stem.
It rejects duplicate locales and existing files.

Use `--localizable-strings` to inspect the nonempty translations from
the compiled graph by object ID and property. This action defaults to XML.
For structured diagnostics, select `xml1` or `binary1` explicitly. Read
the plist from standard output and check the exit code. Diagnostic types
identify severity. Apple-specific diagnostic codes are unavailable.

## Supported resources

- Compile UIKit XIB files and reachable storyboard scenes. The compiler
  writes NIBArchive tables and a binary storyboard index.
- Connect controllers with relationship, show, presentation, custom or
  unwind segues. Use outlets, outlet collections and target actions.
- Use navigation, tab, split, table and collection controllers. Views
  include stack views, scroll views, labels, fields, buttons, sliders,
  switches, steppers, pickers, bars, visual effects and WKWebView.
- Use layout guides, constraints, priorities, size variations, fonts,
  asset colors, system images and runtime attributes. Put the document
  in Base.lproj for localizable strings.
- In minimal documents without Xcode metadata, vary alpha, clipping, label line counts, highlighted images and optional
  constraint priorities by size class. Vary content mode, plain text
  alignment, user interaction, multiple touches, subview resizing and
  context clearing. Use directional margins for adaptive leading and
  trailing insets. Keep priorities below 1000 in
  all classes when they vary. Configure symbol size and weight with
  a system font. Assign accessibility identifiers to menus and commands.
- With `toolsVersion` on targets 26 and 27, use `--warnings` to see
  inline variations that Apple omits. These include the label settings
  above, the highlighted flag on images and changes to constraint
  priority. Keyed children and changes to constraint constants can survive.
- Launch screens require one standard controller. Remove custom classes,
  connections and runtime attributes. The compiler retains
  the launch filenames and supports FlutterViewController in Main.storyboard.

Support varies by property and deployment target. The compiler rejects
unsupported graph features, missing destinations, DTDs, duplicate IDs
and documents above 32 MiB, 250,000 nodes or 128 levels. It does not
write legacy keyed archives or implement every Apple CLI operation.
The Windows tests check file structure. Validate the final UI on iOS.

## Tests

Run `cargo test --locked --offline` from the crate directory. The tests compare reference fingerprints and decode the four
NIB tables independently. They follow object references and view links.

The archive tests check controller guide attachments and constraint order.
See [measured compatibility](#measured-compatibility) for the remaining archive differences.

### Compare Apple output

Use Python 3.9 or later. Run each capture on a Mac with the matching
Xcode selected. Use a new directory for each capture. Copy the reference
directories to the test host. Use the same checkout on both hosts.

~~~text
python3 tests/compare_apple.py target/apple26 --capture 26.0
python3 tests/compare_apple.py target/apple27 --capture 27.0
cargo build --locked --offline
python3 tests/compare_apple.py target/apple26 --compiler target/debug/xibtool
python3 tests/compare_apple.py target/apple27 --compiler target/debug/xibtool
~~~

On Windows, use python and append .exe to the compiler path. The comparison
checks source hashes and reports missing, extra and different files.
A byte difference fails the check even if plist values match. Local tests
decode adaptive properties on both targets. Run the app in UIKit to
verify loading, rendering and interaction.

### Check UIKit on a simulator

On an Apple Silicon Mac, install the matching iPhone simulator runtime.
Run each command with the corresponding Xcode selected.

~~~text
python3 tests/simulator.py 26.0 target/debug/xibtool
python3 tests/simulator.py 27.0 target/debug/xibtool
~~~

The check creates a temporary simulator. It loads Panel, Adaptive and
Launch from separate apps built with Apple and local resources. It
compares view types, dimensions and label properties. It deletes the
simulator when the check ends. To test an existing directory of compiled
resources, replace the compiler argument with `--resources DIRECTORY`.

### Measured compatibility

With Xcode 26.6 (17F113) and 27.1 (27A9275), the seven local documents
produced 17 identical files per target. The iPhone comparison selects the Cocoa Touch fixtures. It adds missing
document metadata, dependencies and first responders to copies of the
inputs before it runs either compiler. On iOS 26.5 and 27.1, UIKit loaded
fresh Apple builds and captured copies of Panel, Adaptive and Launch.
The Windows compiler produced the same bytes. This check covers loading
and the properties read by the probe. It does not cover interaction or
physical devices.

The extended comparison uses the 70 top-level documents in
[StoryboardSample](https://github.com/matinzd/paron/tree/156add9923a96571c189013853c0119b779c4a3c/fixtures/StoryboardSample).
Use the selected Xcode for capture, then copy the entire corpus directory
to the local host. Repeat with target 27.0 and a separate directory.

~~~text
python3 tests/compare_corpus.py target/corpus26 --capture path/to/StoryboardSample --target 26.0
python3 -B tests/compare_corpus.py target/corpus26 --compiler target/debug/xibtool
~~~

| Target | Identical files | Different NIBs | Equal plists with different bytes | Local only |
| --- | ---: | ---: | ---: | ---: |
| 26.0 | 390 / 399 | 9 | 0 | 3 |
| 27.0 | 398 / 402 | 4 | 0 | 0 |

Of 22 XIB files, 21 matched on target 26 and 20 matched on target 27.
Storyboard bundles matched in 369 of 377 files on target 26 and 378 of
380 on target 27. The simulator encoder keeps a content guide referenced
from outside a visual effect. It omits unused guides on legacy collection
cell content views.
The simulator encoder shares font descriptors between list cells.
It adjusts directional margins for indentation and reserves space for
accessories. The buttons and both table row scenes match target 26.
The simulator encoder sizes inline calendar and time controls separately.
It uses the table width for wheel picker headers and preserves refresh
title styles per fragment. It installs fixed child sizes before local
constraints and keeps masked constraints on their parent.

In simulator mode, segmented controls store their segments in nested
views in document order. Toolchain mode places the selected segment last
in the drawing order. Both modes keep the logical segment order.

Both strict comparisons fail. Xcode 26.6 reported an internal error for
Missing.storyboard. The local compiler produced three files for it.
All 47 reference indexes on 26 and 48 on 27 match byte for byte.
On both targets, three NIBs differ only in the order of NSSet members.
They come from SizeClasses.xib, SizeClasses.storyboard and Variations.storyboard.
The strict comparison counts these differences as failures.

On target 26, six more NIBs differ in their decoded properties. Check the
Colours storyboard, both affected Fonts scenes, Text, Translations and Versions.
On target 27, Colours.nib differs in the NSShadowVert and NSShadowColor
entries. Compare the rendered scenes in UIKit before relying on these values.

The simulator layout estimates system text sizes for explicit lines.
It estimates wrapping for plain printable
ASCII text at integer system font sizes from 8 to 17 points. It uses
measured advances and pair spacing. UIKit handles long unbroken words,
other scripts and text that needs more complex layout.

## License notice

See [LICENSE-Paron](LICENSE-Paron) for the MIT notice that covers the
graph builder, color handling, font list and NIB writer.
