# xapp-ibtool

XAppStudio uses this standalone Rust compiler to build iOS Interface Builder resources.

## Build and run

Use stable Rust. From the XAppStudio root, run `pwsh -File ./setup-ibtool.ps1`.
To build and test from the crate directory or the extracted source package,
run `cargo build --locked --release` and `cargo test --locked`.

```text
xapp-ibtool --compile Panel.nib Panel.xib --minimum-deployment-target 16.0 --module Demo
xapp-ibtool --compile Launch.storyboardc Launch.storyboard --minimum-deployment-target 16.0 --module Demo
xapp-ibtool --compilation-directory Build/Base.lproj Base.lproj/Main.storyboard --module Demo
xapp-ibtool --compilation-directory Build/Base.lproj Base.lproj/Details.storyboard --module Demo
xapp-ibtool --link App Build/Base.lproj/Main.storyboardc Build/Base.lproj/Details.storyboardc
xapp-ibtool Main.storyboard --generate-strings-file Main.strings --module Demo
```

Choose a new output path. Options can precede or follow the input. Supply
`--module` for Swift classes that inherit the target module. Use
`--minimum-deployment-target` to select the layout rules. The compiler
targets iOS 15 and later. Use `--warnings` to see additional diagnostics.

Use one action per invocation. Use `--compilation-directory` to derive
the output name from one input. Pass the localization directory explicitly.
Use `--link` to publish flat storyboard packages together. The linker
checks the index, controller NIB names and archive headers. It resolves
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
- Vary alpha, clipping, label line counts, highlighted images and optional
  constraint priorities by size class. Keep priorities below 1000 in
  all classes when they vary. Configure symbol size and weight with
  a system font. Assign accessibility identifiers to menus and commands.
- Launch screens require one standard controller. Remove custom classes,
  connections and runtime attributes. The compiler retains
  the launch filenames and supports FlutterViewController in Main.storyboard.

Support varies by property and deployment target. The compiler rejects
unsupported graph features, missing destinations, DTDs, duplicate IDs
and documents above 32 MiB, 250,000 nodes or 128 levels. It does not
write legacy keyed archives or implement every Apple CLI operation.
The Windows tests check file structure. Validate the final UI on iOS.

## Tests

Run `cargo test --locked --offline --profile windows -p xibtool` from the
workspace. The tests compare reference fingerprints and decode the four
NIB tables independently. They follow object references and view links.

The archive tests check controller guide attachments and constraint order.
See the [reference comparison](https://github.com/XAppTools/XAppStudio/blob/main/docs/ios-resource-compilers.md#reference-comparison)
for nested cell archives, key ordering and remaining trait set differences.

## License notice

See [LICENSE-Paron](LICENSE-Paron) for the MIT notice that covers the
graph builder, color handling, font list and NIB writer.
