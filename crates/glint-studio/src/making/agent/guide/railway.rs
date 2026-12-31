//! The guide's first example: a painted toy train by day, with every call that makes it. A test makes it again, so that
//! no agent learns from something that Glint refuses.

use super::steps::{Step, svg};
use serde_json::json;
use std::sync::LazyLock;

const HEAD: &str = "<svg viewBox='0 0 2000 100'><defs>
<linearGradient id='f' x1='900' x2='1400' y1='0' y2='0' gradientUnits='userSpaceOnUse'>
<stop offset='0' stop-color='#fff' stop-opacity='0'/><stop offset='1' stop-color='#fff'/></linearGradient>
<mask id='m' maskUnits='userSpaceOnUse' x='0' y='0' width='2000' height='100'>
<rect width='2000' height='100' fill='url(#f)'/></mask>
<g id='w'><circle r='7' fill='#2b3044'/><circle r='7' fill='none' stroke='#f3ecd9' stroke-width='1.4'/>
<circle r='2.4' fill='#e8b23a'/></g>
<g id='a'><path d='M0 74h60v26h-9v-6a21 21 0 0 0-42 0v6H0z' fill='#d8a873'/><path d='M0 74h60v5H0z' fill='#e9c394'/>
<path d='M9 100v-6a21 21 0 0 1 42 0v6h-3v-5a18 18 0 0 0-36 0v5z' fill='#b98350'/></g>
<g id='v'><use href='#a'/><use href='#a' x='60'/><use href='#a' x='120'/><use href='#a' x='180'/>
<use href='#a' x='240'/></g>
<g id='t'><path d='M-1.6 0h3.2v-12h-3.2z' fill='#8a5a3a'/>
<path d='M0-46C9-34 13-24 13-18a13 11 0 0 1-26 0C-13-24-9-34 0-46z' fill='@green'/>
<path d='M0-46C9-34 13-24 13-18a13 11 0 0 1-13 11z' fill='#000' fill-opacity='.14'/></g></defs>
<g mask='url(#m)'><path d='M880 100C1000 66 1100 58 1210 70S1420 92 1540 70 1780 40 2000 62V100z' fill='@green-30'/>
<path d='M880 100C1040 84 1160 80 1290 88S1600 98 1740 80 1900 66 2000 72V100z' fill='@green-50'/>
<use href='#t' x='1262' y='92'/><use href='#t' transform='translate(1300 96) scale(1.25)'/>
<use href='#t' transform='translate(1352 93) scale(.8)'/>
<use href='#v' x='900'/><use href='#v' x='1200'/><use href='#v' x='1500'/><use href='#v' x='1800'/>
<path d='M880 71.5H2000' stroke='#7a4a2c' stroke-width='3'/></g>
<g fill='#fff' stroke='#a9c6d0' stroke-width='1.5'><circle cx='1942' cy='11' r='6'/><circle cx='1924' cy='8' r='8'/>
<circle cx='1900' cy='6' r='9'/><circle cx='1850' cy='10' r='9'/><circle cx='1824' cy='14' r='7'/></g>
<path d='M1500 62H1876' stroke='#2b3044' stroke-width='3.5'/>
<rect x='1869' y='58' width='98' height='5' fill='#2b3044'/><path d='M1962 58l13 13h-15z' fill='#e8b23a'/>
<rect x='1906' y='34' width='56' height='24' rx='9' fill='#c9352c'/>
<rect x='1910' y='36' width='48' height='6' rx='3' fill='#fff' fill-opacity='.25'/>
<path d='M1925 34h3.5v24h-3.5zM1941 34h3.5v24h-3.5z' fill='#e8b23a'/><circle cx='1960' cy='46' r='5' fill='#ffe9a8'/>
<path d='M1942 34l-2-13h15l-2 13z' fill='#2b3044'/><rect x='1939' y='17' width='21' height='6' rx='2.5' fill='#e8b23a'/>
<path d='M1913 34a7 7 0 0 1 14 0z' fill='#e8b23a'/><rect x='1872' y='22' width='38' height='37' rx='3' fill='#c9352c'/>
<rect x='1867' y='17' width='48' height='7' rx='3.5' fill='#2b3044'/>
<rect x='1881' y='29' width='20' height='14' rx='2.5' fill='#ffe9a8'/>
<use href='#w' x='1948' y='65'/><use href='#w' x='1930' y='65'/>
<use href='#w' transform='translate(1892 62) scale(1.45)'/>
<path d='M1848 40c-4-9-14-10-20-6-6-8-18-8-23 0-6-3-13 0-14 6z' fill='#6d4a34'/>
<path d='M1856 38h-72l5 23h62z' fill='#3d7fba'/><path d='M1856 38h-72l1.3 6h69.4z' fill='#fff' fill-opacity='.28'/>
<use href='#w' x='1838' y='65'/><use href='#w' x='1802' y='65'/>
<rect x='1682' y='30' width='86' height='31' rx='4' fill='#4d8a45'/>
<rect x='1678' y='26' width='94' height='7' rx='3.5' fill='#f3ecd9'/>
<path d='M1745 38h15v11h-15zM1725 38h15v11h-15zM1705 38h15v11h-15zM1688 38h12v11h-12z' fill='#ffe9a8'/>
<path d='M1682 54h86v3h-86z' fill='#e8b23a'/><use href='#w' x='1748' y='65'/><use href='#w' x='1702' y='65'/>
<rect x='1590' y='30' width='76' height='31' rx='4' fill='#e8a628'/>
<rect x='1586' y='26' width='84' height='7' rx='3.5' fill='#8f5a1d'/>
<rect x='1617' y='38' width='22' height='23' rx='2' fill='#8f5a1d' fill-opacity='.55'/>
<use href='#w' x='1648' y='65'/><use href='#w' x='1608' y='65'/>
<rect x='1492' y='34' width='80' height='26' rx='13' fill='#7d589f'/>
<rect x='1500' y='37' width='64' height='6' rx='3' fill='#fff' fill-opacity='.25'/>
<path d='M1524 28h16v7h-16z' fill='#2b3044'/><use href='#w' x='1552' y='65'/><use href='#w' x='1512' y='65'/></svg>";

const SCENE: &str = "<svg viewBox='0 0 1600 1000'><defs>
<path id='c' d='M20 40a20 20 0 0 1 6-39 30 30 0 0 1 56-4 22 22 0 0 1 34 14 15 15 0 0 1-2 29z'/>
<g id='t'><path d='M-3 0h6v-26h-6z' fill='@orange-70'/>
<path d='M0-104C20-76 30-56 30-42a30 25 0 0 1-60 0C-30-56-20-76 0-104z' fill='@green-80'/></g></defs>
<g fill='@sheet-60'><use href='#c' x='26' y='600'/><use href='#c' transform='translate(210 520) scale(.8)'/>
<use href='#c' transform='translate(520 180) scale(1.3)'/>
<use href='#c' transform='translate(1330 300) scale(1.4)'/></g>
<path d='M0 838C110 760 250 748 380 806S700 880 940 800 1350 730 1600 806V1000H0z' fill='@green-30'/>
<path d='M0 900C130 846 300 858 470 892S860 900 1100 862 1440 850 1600 880V1000H0z' fill='@green-50'/>
<use href='#t' transform='translate(24 896) scale(.9)'/><use href='#t' transform='translate(206 892) scale(1.1)'/>
<use href='#t' x='262' y='888'/><use href='#t' x='700' y='906'/>
<use href='#t' transform='translate(1240 872) scale(1.2)'/>
<path d='M56 904v-76h118v76z' fill='@orange-40'/><path d='M44 830l28-42h86l28 42z' fill='@red'/>
<path d='M68 846h20v24H68zM142 846h20v24h-20z' fill='#ffe9a8'/><path d='M103 846h24v58h-24z' fill='@folder'/>
<path d='M0 928h1600M0 950h1600' stroke='@text-60' stroke-width='4'/>
<path d='M0 962C200 950 500 968 800 960S1300 952 1600 962V1000H0z' fill='@green-70'/></svg>";

const SIGNAL: &str = "<svg viewBox='0 0 48 48'><path d='M21 18h6v28h-6zM13 43h22v4H13z' fill='@text'/>
<rect x='13' y='1' width='22' height='33' rx='11' fill='@text'/><circle cx='24' cy='11.5' r='6.2' fill='#e8453a'/>
<circle cx='24' cy='25' r='6.2' fill='#6fce62'/></svg>";

/// A wagon with something in it.
const WAGON: &str = "<svg viewBox='0 0 48 48'>{load}
<path d='M4 18h40l-3 17H7z' fill='@folder'/><path d='M4 18h40l-.9 5H4.9z' fill='#fff' fill-opacity='.32'/>
<rect x='1' y='33' width='46' height='3.6' rx='1.8' fill='@text'/>
<circle cx='14' cy='38.5' r='6.5' fill='@text'/><circle cx='34' cy='38.5' r='6.5' fill='@text'/></svg>";

fn wagon(load: &str) -> String {
    svg(&WAGON.replace("{load}", load))
}

/// All steps of it.
pub static RAILWAY: LazyLock<Vec<Step>> = LazyLock::new(|| {
    vec![
        Step {
            says: "The wish was “something cheerful for my kid's photos”. The idea: it is like a painted wooden \
                   train in the morning. Milk glass sky, cream paper, engine red, wagon blue; everything round, \
                   thick and a little glossy; the engine is the one loud thing.",
            tool: "change_theme",
            input: json!({
                "step": "Painted wood, morning light",
                "see": "window",
                "changes": {
                    "backdrop": "solid",
                    "glowStrength": 0,
                    "corners": "round",
                    "lines": "none",
                    "sheet": "card",
                    "seeThrough": 0,
                    "marks": "solid",
                    "strokes": "thick",
                    "motion": "springy",
                    "tabs": "folder",
                    "address": "pill",
                    "barFill": "ink",
                    "head": "poster",
                    "headPicture": false,
                    "headChips": false,
                    "headBand": false,
                    "headWeight": "heavy",
                    "headFont": "Trebuchet MS",
                    "font": "Trebuchet MS",
                    "light": {
                        "window": "#cfe3ea",
                        "sheet": "#fdf7e8",
                        "panel": "#fffdf6",
                        "text": "#2b3044",
                        "quiet": "#585d73",
                        "accent": "#b92f27",
                        "folder": "#3d7fba",
                        "red": "#c9352c",
                        "orange": "#dd7a2a",
                        "yellow": "#b98a12",
                        "green": "#4d8a45",
                        "teal": "#2d8a83",
                        "blue": "#3570ab",
                        "purple": "#7d589f",
                        "pink": "#c65b7c",
                    },
                    "dark": {
                        "window": "#131a35",
                        "sheet": "#1b2345",
                        "panel": "#273160",
                        "text": "#f3ecd9",
                        "quiet": "#a5a9c6",
                        "accent": "#ff7a66",
                        "folder": "#5c9ce0",
                        "red": "#ff7a66",
                        "orange": "#f79b52",
                        "yellow": "#ffc64d",
                        "green": "#7fc074",
                        "teal": "#5cc3b8",
                        "blue": "#6ba6ea",
                        "purple": "#b18fdc",
                        "pink": "#f08fae",
                    },
                },
            }),
        },
        Step {
            says: "The boxes first: a viaduct y 74-100 from x 900 to the end, the track at y 71.5, wheels with \
                   their middle at y 65; engine x 1867-1975, y 6-72; four wagons to its left, each about 85 wide \
                   and 18 apart, every one of another kind and color; two rows of hills behind. The first try \
                   had the engine at x 1500, driving to the left: it was behind the name and one saw nothing of \
                   it. So the train was turned round.",
            tool: "draw",
            input: json!({
                "name": "head",
                "step": "A train on its way over the bridge",
                "svg": svg(HEAD),
            }),
        },
        Step {
            says: "Then the same as `head-dark`: the same shapes, with ink #0c1026, windows and lamp #ffd98a, \
                   bricks #8d6a4c, smoke #8f97c4 at .35, ten small stars, and a beam of light before the lamp. \
                   The hills go dark by themselves, as they are @green-30. Then folders, files and places in one \
                   call (ticket and sign are in the topic “icons”). Each folder is the same wagon with another \
                   load:",
            tool: "change_theme",
            input: json!({
                "step": "Wagons, tickets and signs",
                "see": "icons",
                "changes": {
                    "drawings": {
                        "folder": wagon(
                            "<path d='M10 8l13-2 2 14-13 2z' fill='#fffdf6'/><path d='M25 5l12 2-2 15-12-2z' \
                             fill='#f0dfb8'/>"
                        ),
                        "folder-pictures": wagon(
                            "<rect x='9' y='1.5' width='30' height='20' rx='1.5' fill='#e8b23a'/><path d='M12.5 \
                             5h23v15h-23z' fill='#bfe3ee'/><circle cx='30' cy='9.5' r='2.8' \
                             fill='#fff3b0'/><path d='M12.5 20l8-9 6 6 3-3 6 6z' fill='#4d8a45'/>"
                        ),
                    },
                },
            }),
        },
        Step {
            says: "A scene for the sidebar's foot. The station stands at x 44-186, y 788-904, so it is seen in \
                   every window, and the rest is hills that go on to the right behind the sheet. Every color is \
                   a name with a number, so it needs no second drawing for the night:",
            tool: "draw",
            input: json!({
                "name": "scene",
                "step": "A station in the green hills",
                "svg": svg(SCENE),
            }),
        },
        Step {
            says: "A sign for the title bar, which is only 20 high: one thing, three shapes.",
            tool: "draw",
            input: json!({
                "name": "signal",
                "for": "emblem",
                "step": "A signal in the corner",
                "svg": svg(SIGNAL),
            }),
        },
        Step {
            says: "After `see_theme` of both sides and `check_theme` (the first accent, #d8453a, was too light to \
                   be read on the sky, so it became #b92f27) the end:",
            tool: "finish",
            input: json!({
                "name": "Branch Line",
                "about": "A painted wooden train on its way through green hills, with wagons as folders and tickets as files",
                "tags": ["cute", "colorful", "warm"],
            }),
        },
    ]
});
