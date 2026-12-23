//! Drawings as the programs write them that people draw with, and as people write them by hand.

/// Every sample, by where it is from.
pub(super) const ALL: &[(&str, &str)] = &[
    ("figma", FIGMA),
    ("figma-wide-colors", FIGMA_WIDE_COLORS),
    ("figma-glass", FIGMA_GLASS),
    ("illustrator", ILLUSTRATOR),
    ("illustrator-old", ILLUSTRATOR_OLD),
    ("inkscape", INKSCAPE),
    ("inkscape-plain", INKSCAPE_PLAIN),
    ("affinity", AFFINITY),
    ("boxy", BOXY),
    ("sketch", SKETCH),
    ("corel", COREL),
    ("lucide", LUCIDE),
    ("tabler", TABLER),
    ("bootstrap", BOOTSTRAP),
    ("phosphor", PHOSPHOR),
    ("material-symbols", MATERIAL_SYMBOLS),
    ("font-awesome", FONT_AWESOME),
    ("svg-repo", SVG_REPO),
    ("python", PYTHON),
    ("scene", SCENE),
    ("tile", TILE),
    ("folder", FOLDER),
    ("badge", BADGE),
];

/// A folder as Figma exports it: a clip round everything, a shadow, a mask, and a gradient whose first stop has no
/// offset.
pub(super) const FIGMA: &str = r##"<svg width="48" height="48" viewBox="0 0 48 48" fill="none" xmlns="http://www.w3.org/2000/svg">
<g clip-path="url(#clip0_12_345)">
<g filter="url(#filter0_d_12_345)">
<path d="M4 12C4 9.79086 5.79086 8 8 8H18.3431C19.404 8 20.4214 8.42143 21.1716 9.17157L24 12H40C42.2091 12 44 13.7909 44 16V36C44 38.2091 42.2091 40 40 40H8C5.79086 40 4 38.2091 4 36V12Z" fill="url(#paint0_linear_12_345)"/>
</g>
<mask id="mask0_12_345" style="mask-type:alpha" maskUnits="userSpaceOnUse" x="4" y="8" width="40" height="32">
<path d="M4 12C4 9.79086 5.79086 8 8 8H18.3431C19.404 8 20.4214 8.42143 21.1716 9.17157L24 12H40C42.2091 12 44 13.7909 44 16V36C44 38.2091 42.2091 40 40 40H8C5.79086 40 4 38.2091 4 36V12Z" fill="#D9D9D9"/>
</mask>
<g mask="url(#mask0_12_345)">
<ellipse cx="24" cy="42" rx="22" ry="12" fill="white" fill-opacity="0.24"/>
<circle cx="37" cy="19" r="6" fill="#FFB020"/>
</g>
<path opacity="0.5" fill-rule="evenodd" clip-rule="evenodd" d="M12 20H24V22H12V20ZM12 26H20V28H12V26Z" fill="black"/>
</g>
<defs>
<filter id="filter0_d_12_345" x="0" y="8" width="48" height="40" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB">
<feFlood flood-opacity="0" result="BackgroundImageFix"/>
<feColorMatrix in="SourceAlpha" type="matrix" values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0" result="hardAlpha"/>
<feOffset dy="4"/>
<feGaussianBlur stdDeviation="2"/>
<feComposite in2="hardAlpha" operator="out"/>
<feColorMatrix type="matrix" values="0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0.25 0"/>
<feBlend mode="normal" in2="BackgroundImageFix" result="effect1_dropShadow_12_345"/>
<feBlend mode="normal" in="SourceGraphic" in2="effect1_dropShadow_12_345" result="shape"/>
</filter>
<linearGradient id="paint0_linear_12_345" x1="24" y1="8" x2="24" y2="40" gradientUnits="userSpaceOnUse">
<stop stop-color="#6E9BFF"/>
<stop offset="1" stop-color="#3D63DD"/>
</linearGradient>
<clipPath id="clip0_12_345">
<rect width="48" height="48" fill="white"/>
</clipPath>
</defs>
</svg>
"##;

/// A folder with a front of glass from Figma. What blurs the back behind it is a page of its own, and says the blur in the
/// words of a web page.
pub(super) const FIGMA_GLASS: &str = r##"<svg width="64" height="64" viewBox="0 0 64 64" fill="none" xmlns="http://www.w3.org/2000/svg">
<path d="M6 16C6 12.6863 8.68629 10 12 10H24.5147C26.106 10 27.6321 10.6321 28.7574 11.7574L33 16H52C55.3137 16 58 18.6863 58 22V30H6V16Z" fill="url(#paint0_linear_3_12)"/>
<foreignObject x="0" y="18" width="64" height="40"><div xmlns="http://www.w3.org/1999/xhtml" style="backdrop-filter:blur(3px);clip-path:url(#bgblur_0_3_12_clip_path);height:100%;width:100%"></div></foreignObject><g data-figma-bg-blur-radius="6">
<rect x="6" y="24" width="52" height="28" rx="6" fill="#7CB0FF" fill-opacity="0.55"/>
<rect x="6.5" y="24.5" width="51" height="27" rx="5.5" stroke="white" stroke-opacity="0.6"/>
</g>
<defs>
<clipPath id="bgblur_0_3_12_clip_path" transform="translate(0 -18)"><rect x="6" y="24" width="52" height="28" rx="6"/>
</clipPath><linearGradient id="paint0_linear_3_12" x1="32" y1="10" x2="32" y2="30" gradientUnits="userSpaceOnUse">
<stop stop-color="#2F6BFF"/>
<stop offset="1" stop-color="#1B3FA8"/>
</linearGradient>
</defs>
</svg>
"##;

/// One of a Figma file in the wide colors of newer screens: each is said twice, the second time in a way that is new.
/// The one of a variable has its name before it.
pub(super) const FIGMA_WIDE_COLORS: &str = r##"<svg width="24" height="24" viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg">
<rect x="2" y="2" width="20" height="20" rx="5" fill="#0D99FF" style="fill:#0D99FF;fill:color(display-p3 0.0510 0.6000 1.0000);fill-opacity:1;"/>
<path d="M7 12.5L10.5 16L17 8.5" stroke="var(--stroke-0, white)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" style="stroke:white;stroke-opacity:1;"/>
<circle cx="19" cy="5" r="4" fill="#F24822" stroke="#1E1E1E" style="fill:#F24822;fill:color(display-p3 0.9490 0.2824 0.1333);fill-opacity:1;stroke:#1E1E1E;stroke:color(display-p3 0.1176 0.1176 0.1176);stroke-opacity:1;"/>
</svg>
"##;

/// A tile as Illustrator exports it today: classes for everything, with more than one rule for some.
pub(super) const ILLUSTRATOR: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<svg id="Layer_2" data-name="Layer 2" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 64 64">
  <defs>
    <style>
      .cls-1 {
        fill: url(#linear-gradient);
      }

      .cls-1, .cls-2 {
        stroke-width: 0px;
      }

      .cls-2 {
        fill: #fff;
        opacity: .6;
      }

      .cls-3 {
        fill: none;
        stroke: #1d1d1b;
        stroke-miterlimit: 10;
        stroke-width: 4px;
      }
    </style>
    <linearGradient id="linear-gradient" x1="32" y1="4" x2="32" y2="60" gradientTransform="translate(0 64) scale(1 -1)" gradientUnits="userSpaceOnUse">
      <stop offset="0" stop-color="#f7931e"/>
      <stop offset=".5" stop-color="#fbb03b"/>
      <stop offset="1" stop-color="#fcee21"/>
    </linearGradient>
  </defs>
  <g id="Layer_1-2" data-name="Layer 1">
    <rect class="cls-1" x="4" y="4" width="56" height="56" rx="12" ry="12"/>
    <circle class="cls-2" cx="32" cy="32" r="20"/>
    <polyline class="cls-3" points="20 32 29 41 45 23"/>
  </g>
</svg>
"##;

/// One as Illustrator exported it for years: a public document type, a sheet of its own kind of classes, and what cuts
/// a layer kept apart and used.
pub(super) const ILLUSTRATOR_OLD: &str = r##"<?xml version="1.0" encoding="utf-8"?>
<!-- Generator: Adobe Illustrator 24.0.1, SVG Export Plug-In . SVG Version: 6.00 Build 0)  -->
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg version="1.1" id="Layer_1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" x="0px" y="0px"
	 width="100px" height="80px" viewBox="0 0 100 80" style="enable-background:new 0 0 100 80;" xml:space="preserve">
<style type="text/css">
	.st0{clip-path:url(#SVGID_2_);fill:#29ABE2;}
	.st1{clip-path:url(#SVGID_2_);fill:#39B54A;}
	.st2{clip-path:url(#SVGID_2_);fill:none;stroke:#FFFFFF;stroke-width:3;stroke-linecap:round;stroke-miterlimit:10;}
	.st3{opacity:0.3;fill:url(#SVGID_3_);enable-background:new    ;}
</style>
<g>
	<defs>
		<circle id="SVGID_1_" cx="50" cy="40" r="36"/>
	</defs>
	<clipPath id="SVGID_2_">
		<use xlink:href="#SVGID_1_"  style="overflow:visible;"/>
	</clipPath>
	<rect x="10" class="st0" width="80" height="80"/>
	<path class="st1" d="M10,60c12-14,22-14,34-4s24,10,46-8v36H10V60z"/>
	<path class="st2" d="M26,24h18c0-4.4-3.6-8-8-8S26,19.6,26,24z"/>
</g>
<radialGradient id="SVGID_3_" cx="38" cy="26" r="40" gradientUnits="userSpaceOnUse">
	<stop  offset="0" style="stop-color:#FFFFFF"/>
	<stop  offset="1" style="stop-color:#FFFFFF;stop-opacity:0"/>
</radialGradient>
<circle class="st3" cx="50" cy="40" r="36"/>
</svg>
"##;

/// One as Inkscape saves it: millimeters, everything in `style`, gradients that go on from other gradients, and what it
/// remembers of its own window.
pub(super) const INKSCAPE: &str = r##"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!-- Created with Inkscape (http://www.inkscape.org/) -->

<svg
   width="50mm"
   height="40mm"
   viewBox="0 0 50 40"
   version="1.1"
   id="svg5"
   inkscape:version="1.3.2 (091e20e, 2023-11-25)"
   sodipodi:docname="lamp.svg"
   xmlns:inkscape="http://www.inkscape.org/namespaces/inkscape"
   xmlns:sodipodi="http://sodipodi.sourceforge.net/DTD/sodipodi-0.dtd"
   xmlns:xlink="http://www.w3.org/1999/xlink"
   xmlns="http://www.w3.org/2000/svg"
   xmlns:svg="http://www.w3.org/2000/svg">
  <sodipodi:namedview
     id="namedview7"
     pagecolor="#ffffff"
     bordercolor="#666666"
     inkscape:zoom="0.74">
    <inkscape:grid type="xygrid" id="grid1" />
  </sodipodi:namedview>
  <defs
     id="defs2">
    <linearGradient
       inkscape:collect="always"
       id="linearGradient1024">
      <stop
         style="stop-color:#5f2d8c;stop-opacity:1;"
         offset="0"
         id="stop1020" />
      <stop
         style="stop-color:#ff8f5a;stop-opacity:1"
         offset="1"
         id="stop1022" />
    </linearGradient>
    <linearGradient
       inkscape:collect="always"
       xlink:href="#linearGradient1024"
       id="linearGradient1026"
       x1="25"
       y1="0"
       x2="25"
       y2="30"
       gradientUnits="userSpaceOnUse"
       gradientTransform="matrix(1,0,0,1.1,0,-1.5)" />
    <inkscape:path-effect
       effect="spiro"
       id="path-effect900"
       is_visible="true" />
    <marker
       style="overflow:visible"
       id="Arrow1"
       refX="0"
       refY="0"
       orient="auto">
      <path
         d="M 0,0 5,-5 -12.5,0 5,5 Z"
         id="path1" />
    </marker>
  </defs>
  <metadata
     id="metadata5">
    <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:cc="http://creativecommons.org/ns#">
      <cc:Work rdf:about="">
        <dc:format xmlns:dc="http://purl.org/dc/elements/1.1/">image/svg+xml</dc:format>
      </cc:Work>
    </rdf:RDF>
  </metadata>
  <g
     inkscape:label="Layer 1"
     inkscape:groupmode="layer"
     id="layer1"
     transform="translate(-10,-20)">
    <rect
       style="fill:url(#linearGradient1026);fill-opacity:1;fill-rule:evenodd;stroke:none;stroke-width:0.264583px;stroke-linecap:butt;stroke-linejoin:miter;stroke-opacity:1"
       id="rect846"
       width="50"
       height="40"
       x="10"
       y="20" />
    <path
       style="color:#000000;font-variation-settings:normal;opacity:1;fill:#26123b;fill-opacity:1;stroke:none;stroke-width:1.05833;stroke-dasharray:none;stop-color:#000000;-inkscape-stroke:none;paint-order:markers stroke fill"
       d="m 10,60 0,-9 c 6,-5 11,-7 17,-4 7,3.5 12,2 17,-1.5 5,-3.2 10,-3 16,1.5 v 13 z"
       id="path900"
       inkscape:original-d="M 10,60 V 51"
       sodipodi:nodetypes="ccccccc" />
    <circle
       style="fill:#fff4d6;fill-opacity:0.92;stroke:#ffffff;stroke-width:0.6;stroke-dasharray:1.2, 0.6;stroke-dashoffset:0.3"
       id="path1000"
       cx="46"
       cy="30"
       r="4.5" />
    <path
       style="fill:none;stroke:#ffffff;stroke-width:0.5;stroke-linecap:round;display:none"
       d="M 12,22 20,30"
       id="path1002" />
  </g>
</svg>
"##;

/// One as Inkscape writes it for other programs, with a layer turned and a copy of a shape.
pub(super) const INKSCAPE_PLAIN: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<svg width="120" height="120" version="1.1" viewBox="0 0 120 120" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
 <g transform="rotate(-15 60 60)" fill="#2e7d6b" stroke="#0f3b33" stroke-width="2">
  <path id="a" d="m60 20c12 0 20 14 20 30s-8 26-20 26-20-10-20-26 8-30 20-30z"/>
  <use transform="matrix(.7 0 0 .7 -18 34)" width="100%" height="100%" xlink:href="#a"/>
  <use transform="translate(36 34) scale(.7)" xlink:href="#a" style="opacity:.6"/>
 </g>
</svg>
"##;

/// A folder as Affinity Designer exports it: as large as what it is in, and gradients that lie on a matrix.
pub(super) const AFFINITY: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg width="100%" height="100%" viewBox="0 0 128 128" version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" xml:space="preserve" xmlns:serif="http://www.serif.com/" style="fill-rule:evenodd;clip-rule:evenodd;stroke-linecap:round;stroke-linejoin:round;stroke-miterlimit:1.5;">
    <g transform="matrix(1,0,0,1,-320,-64)">
        <g id="Folder-Open" serif:id="Folder Open" transform="matrix(1,0,0,1,320,64)">
            <rect x="0" y="0" width="128" height="128" style="fill:none;"/>
            <clipPath id="_clip1">
                <rect x="8" y="24" width="112" height="84"/>
            </clipPath>
            <g clip-path="url(#_clip1)">
                <path d="M8,36C8,29.4 13.4,24 20,24L46,24L58,36L108,36C114.6,36 120,41.4 120,48L120,120L8,120L8,36Z" style="fill:url(#_Linear2);"/>
                <g transform="matrix(0.707107,0.707107,-0.707107,0.707107,64,30)">
                    <rect x="20" y="20" width="24" height="24" style="fill:rgb(255,255,255);fill-opacity:0.85;"/>
                </g>
                <path d="M20,52L108,52" style="fill:none;stroke:white;stroke-opacity:0.6;stroke-width:4px;"/>
            </g>
        </g>
    </g>
    <defs>
        <linearGradient id="_Linear2" x1="0" y1="0" x2="1" y2="0" gradientUnits="userSpaceOnUse" gradientTransform="matrix(5.38845e-15,88,-88,5.38845e-15,64,24)"><stop offset="0" style="stop-color:rgb(255,201,77);stop-opacity:1"/><stop offset="1" style="stop-color:rgb(240,140,30);stop-opacity:1"/></linearGradient>
    </defs>
</svg>
"#;

/// One as Boxy SVG saves it: styles with spaces, a gradient in quotes, and shapes that turn round their own middle.
pub(super) const BOXY: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<svg viewBox="0 0 200 160" xmlns="http://www.w3.org/2000/svg" xmlns:bx="https://boxy-svg.com">
  <defs>
    <bx:grid x="0" y="0" width="10" height="10"/>
    <linearGradient gradientUnits="userSpaceOnUse" x1="100" y1="20" x2="100" y2="140" id="gradient-0">
      <stop offset="0" style="stop-color: rgb(120, 200, 255);"/>
      <stop offset="1" style="stop-color: hsl(210, 80%, 45%);"/>
    </linearGradient>
  </defs>
  <rect x="30" y="20" width="140" height="120" style="fill: url(&quot;#gradient-0&quot;); stroke: rgb(0, 0, 0); stroke-width: 2px;" rx="16" ry="16"/>
  <path d="M 100 40 L 109 68 L 138 68 L 114 85 L 123 113 L 100 96 L 77 113 L 86 85 L 62 68 L 91 68 Z" style="stroke: rgb(0, 0, 0); fill: rgb(255, 221, 87); transform-box: fill-box; transform-origin: 50% 50%;" transform="matrix(0.866025, 0.5, -0.5, 0.866025, 0, 0)" bx:shape="star 100 80 40 40 0.4 5 1@a1b2c3d4"/>
  <ellipse style="fill: rgba(255, 255, 255, 0.5); stroke: none; transform-origin: 60px 44px;" cx="60" cy="44" rx="18" ry="8" transform="matrix(0.939693, -0.34202, 0.34202, 0.939693, 0, 0)"/>
</svg>
"#;

/// An icon as Sketch exports it: a shape kept apart, which is drawn and is a mask for a layer of one color.
pub(super) const SKETCH: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<svg width="24px" height="24px" viewBox="0 0 24 24" version="1.1" xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
    <!-- Generator: Sketch 52.6 (67491) - http://www.bohemiancoding.com/sketch -->
    <title>icon/folder</title>
    <desc>Created with Sketch.</desc>
    <defs>
        <path d="M10,4 L4,4 C2.9,4 2.01,4.9 2.01,6 L2,18 C2,19.1 2.9,20 4,20 L20,20 C21.1,20 22,19.1 22,18 L22,8 C22,6.9 21.1,6 20,6 L12,6 L10,4 Z" id="path-1"></path>
        <linearGradient x1="50%" y1="0%" x2="50%" y2="100%" id="linearGradient-3">
            <stop stop-color="#FFFFFF" stop-opacity="0.5" offset="0%"></stop>
            <stop stop-color="#000000" stop-opacity="0.5" offset="100%"></stop>
        </linearGradient>
    </defs>
    <g id="icon/folder" stroke="none" stroke-width="1" fill="none" fill-rule="evenodd">
        <mask id="mask-2" fill="white">
            <use xlink:href="#path-1"></use>
        </mask>
        <use id="Shape" fill="#333333" fill-rule="nonzero" xlink:href="#path-1"></use>
        <g id="Colour" mask="url(#mask-2)" fill="#FF8A00">
            <g transform="translate(0.000000, 1.000000)" id="Rectangle">
                <rect x="0" y="0" width="24" height="24"></rect>
            </g>
        </g>
        <rect id="Shine" fill="url(#linearGradient-3)" mask="url(#mask-2)" x="0" y="0" width="24" height="24"></rect>
    </g>
</svg>
"##;

/// One as Corel's program exports it: a sheet that is kept from being read as tags, and a plane of thousands of units.
pub(super) const COREL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<!-- Creator: CorelDRAW 2021 (64-Bit) -->
<svg xmlns="http://www.w3.org/2000/svg" xml:space="preserve" width="100mm" height="100mm" version="1.1" style="shape-rendering:geometricPrecision; text-rendering:geometricPrecision; image-rendering:optimizeQuality; fill-rule:evenodd; clip-rule:evenodd"
viewBox="0 0 10000 10000"
 xmlns:xlink="http://www.w3.org/1999/xlink"
 xmlns:xodm="http://www.corel.com/coreldraw/odm/2003">
 <defs>
  <style type="text/css">
   <![CDATA[
    .str0 {stroke:#2B2A29;stroke-width:200;stroke-miterlimit:22.9256}
    .fil1 {fill:none}
    .fil0 {fill:#ED3237}
   ]]>
  </style>
 </defs>
 <g id="Layer_x0020_1">
  <metadata id="CorelCorpID_0Corel-Layer"/>
  <path class="fil0" d="M5000 8800c-900,-900 -3700,-2700 -3700,-5000 0,-1200 900,-2100 2000,-2100 700,0 1400,400 1700,1100 300,-700 1000,-1100 1700,-1100 1100,0 2000,900 2000,2100 0,2300 -2800,4100 -3700,5000z"/>
  <polygon class="fil1 str0" points="600,600 9400,600 9400,9400 600,9400 "/>
 </g>
</svg>
"#;

/// An icon of Lucide.
pub(super) const LUCIDE: &str = r#"<!-- @license lucide-static v0.460.0 - ISC -->
<svg
  class="lucide lucide-folder-heart"
  xmlns="http://www.w3.org/2000/svg"
  width="24"
  height="24"
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
>
  <path d="M11 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v1.5" />
  <path d="M13.9 17.45c-1.2-1.2-1.14-2.8-.2-3.73a2.43 2.43 0 0 1 3.44 0l.36.34.34-.34a2.43 2.43 0 0 1 3.45-.01c.95.95 1 2.53-.2 3.74L17.5 21Z" />
</svg>
"#;

/// An icon of Tabler, with the square that none of them shows.
pub(super) const TABLER: &str = r#"<!--
category: Document
tags: [directory, dir]
version: "1.0"
unicode: "eaad"
-->
<svg
  xmlns="http://www.w3.org/2000/svg"
  width="24"
  height="24"
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
>
  <path stroke="none" d="M0 0h24v24H0z" fill="none"/>
  <path d="M5 4h4l3 3h7a2 2 0 0 1 2 2v8a2 2 0 0 1 -2 2h-14a2 2 0 0 1 -2 -2v-11a2 2 0 0 1 2 -2" />
</svg>
"#;

/// An icon of Bootstrap, whose numbers run into each other wherever they can.
pub(super) const BOOTSTRAP: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" fill="currentColor" class="bi bi-folder-fill" viewBox="0 0 16 16">
  <path d="M9.828 3h3.982a2 2 0 0 1 1.992 2.181l-.637 7A2 2 0 0 1 13.174 14H2.825a2 2 0 0 1-1.991-1.819l-.637-7a2 2 0 0 1 .342-1.31L.5 3a2 2 0 0 1 2-2h3.672a2 2 0 0 1 1.414.586l.828.828A2 2 0 0 0 9.828 3m-8.322.12q.322-.119.684-.12h5.396l-.707-.707A1 1 0 0 0 6.172 2H2.5a1 1 0 0 0-1 .981z"/>
</svg>
"#;

/// An icon of Phosphor in two tones.
pub(super) const PHOSPHOR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" fill="#000000" viewBox="0 0 256 256"><path d="M128,80,98.34,50.34A8,8,0,0,0,92.69,48H40a8,8,0,0,0-8,8V80Z" opacity="0.2"></path><path d="M216,72H131.31L104,44.69A15.86,15.86,0,0,0,92.69,40H40A16,16,0,0,0,24,56V200.62A15.4,15.4,0,0,0,39.38,216H216.89A15.13,15.13,0,0,0,232,200.89V88A16,16,0,0,0,216,72ZM92.69,56l16,16H40V56ZM216,200H40V88H216Z"></path></svg>
"##;

/// A Material Symbol, which stands above the start of its plane and says no color.
pub(super) const MATERIAL_SYMBOLS: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" height="24" viewBox="0 -960 960 960" width="24"><path d="M160-160q-33 0-56.5-23.5T80-240v-480q0-33 23.5-56.5T160-800h240l80 80h320q33 0 56.5 23.5T880-640v400q0 33-23.5 56.5T800-160H160Zm0-80h640v-400H447l-80-80H160v480Zm0 0v-480 480Z"/></svg>"#;

/// An icon of Font Awesome, with the address of its license in it.
pub(super) const FONT_AWESOME: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><!--!Font Awesome Free 6.7.2 by @fontawesome - https://fontawesome.com License - https://fontawesome.com/license/free Copyright 2024 Fonticons, Inc.--><path d="M64 480H448c35.3 0 64-28.7 64-64V160c0-35.3-28.7-64-64-64H288c-10.1 0-19.6-4.7-25.6-12.8L243.2 57.6C231.1 41.5 212.1 32 192 32H64C28.7 32 0 60.7 0 96V416c0 35.3 28.7 64 64 64z"/></svg>"#;

/// One of SVG Repo, turned over by its editor.
pub(super) const SVG_REPO: &str = r##"<?xml version="1.0" encoding="utf-8"?><!-- Uploaded to: SVG Repo, www.svgrepo.com, Generator: SVG Repo Mixer Tools -->
<svg width="800px" height="800px" viewBox="0 0 24 24" fill="none" xmlns="http://www.w3.org/2000/svg" transform="matrix(-1, 0, 0, 1, 0, 0)rotate(45)">
<g id="SVGRepo_bgCarrier" stroke-width="0"/>
<g id="SVGRepo_tracerCarrier" stroke-linecap="round" stroke-linejoin="round"/>
<g id="SVGRepo_iconCarrier"> <path d="M4 12H20M20 12L14 6M20 12L14 18" stroke="#1C274C" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/> </g>
</svg>
"##;

/// One that a program wrote anew, with prefixes of its own for everything.
pub(super) const PYTHON: &str = r##"<ns0:svg xmlns:ns0="http://www.w3.org/2000/svg" xmlns:ns1="http://www.w3.org/1999/xlink" viewBox="0 0 20 10"><ns0:defs><ns0:circle id="dot" r="2" /></ns0:defs><ns0:use ns1:href="#dot" x="5" y="5" fill="tomato" /><ns0:use ns1:href="#dot" transform="translate(14 5) scale(1.5)" fill="SteelBlue" /></ns0:svg>"##;

/// A scene for behind the window, written by hand in the window's colors.
pub(super) const SCENE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 320 180" preserveAspectRatio="xMidYMax slice">
  <defs>
    <linearGradient id="sky" x2="0" y2="1">
      <stop offset="0" stop-color="@accent-30"/>
      <stop offset="100%" stop-color="@window"/>
    </linearGradient>
    <radialGradient id="glow" cx=".72" cy=".3" r=".5">
      <stop stop-color="@yellow" stop-opacity=".8"/>
      <stop offset="1" stop-color="@yellow" stop-opacity="0"/>
    </radialGradient>
    <symbol id="tree" viewBox="0 0 10 20">
      <path d="M5 0L10 14H0Z"/>
      <path d="M4 14h2v6H4z" fill="#5b3a1e"/>
    </symbol>
    <mask id="fade">
      <rect width="100%" height="100%" fill="white"/>
      <circle cx="230" cy="54" r="12"/>
    </mask>
    <clipPath id="ground"><path d="M0 130Q80 100 160 128T320 120V180H0Z"/></clipPath>
  </defs>
  <rect width="100%" height="100%" fill="url(#sky)"/>
  <rect width="100%" height="100%" fill="url(#glow)" mask="url(#fade)"/>
  <circle cx="230" cy="54" r="16" fill="none" stroke="@yellow" stroke-width="3" stroke-dasharray="2 5" stroke-linecap="round"/>
  <g clip-path="url(#ground)">
    <rect width="320" height="180" fill="@green-40"/>
    <path d="M0 150Q80 130 160 150T320 150V180H0Z" fill="@green-60"/>
  </g>
  <g fill="@green">
    <use href="#tree" x="40" y="92" width="20" height="40"/>
    <use href="#tree" x="64" y="100" width="15" height="30" opacity=".7"/>
    <use href="#tree" x="270" y="84" width="24" height="48" fill="@teal"/>
  </g>
</svg>
"##;

/// A tile that repeats, with a drawing in the drawing.
pub(super) const TILE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">
  <g fill="none" stroke="@quiet-25" stroke-width="1.5">
    <path d="M0 20 20 0 40 20 20 40Z"/>
    <circle cx="20" cy="20" r="6"/>
  </g>
  <svg x="14" y="14" width="12" height="12" viewBox="0 0 24 24"><path d="M12 4l2.4 5 5.6.8-4 4 1 5.6-5-2.7-5 2.7 1-5.6-4-4 5.6-.8z" fill="@accent-40"/></svg>
</svg>
"#;

/// A folder with a place for the sign of its kind.
pub(super) const FOLDER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 48 48">
  <path fill="@dark" d="M4 10a4 4 0 0 1 4-4h10l5 5h17a4 4 0 0 1 4 4v3H4z"/>
  <rect x="4" y="14" width="40" height="28" rx="4" fill="@color"/>
  <path d="M8 14h32a4 4 0 0 1 4 4v1a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v-1a4 4 0 0 1 4-4" fill="@light"/>
  <rect id="Mark" x="16" y="20" width="16" height="16" fill="#ffffff" fill-opacity=".9"/>
</svg>
"##;

/// A sticker of a few plain shapes, one of each kind.
pub(super) const BADGE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 60" stroke-linecap="round">
  <polygon points="30,2 38,20 58,22 43,36 47,56 30,46 13,56 17,36 2,22 22,20" fill="gold" stroke="darkorange" stroke-width="2" stroke-linejoin="round"/>
  <ellipse cx="30" cy="31" rx="9" ry="7" fill="#fffc"/>
  <line x1="26" y1="31" x2="34" y2="31" stroke="hsl(24 90% 40%)" stroke-width="2"/>
  <polyline points="28,28 26,31 28,34" fill="none" stroke="rgb(76% 32% 4% / 80%)"/>
</svg>
"##;
