use super::*;

#[test]
fn no_menu_is_as_tall_as_the_window() {
    // A small window: up to 80 %, at most 480.
    assert_eq!(menu_height_cap(px(630.)), px(480.));
    // A taller one: three quarters (a picture's menu, about 515 px, shows whole).
    assert_eq!(menu_height_cap(px(780.)), px(585.));
    // A big one: never more than 600.
    assert_eq!(menu_height_cap(px(1400.)), px(600.));
    // A small one: 80 %.
    assert_eq!(menu_height_cap(px(300.)), px(240.));
    // A window shorter than the 160 px floor: never taller than the window itself.
    assert_eq!(menu_height_cap(px(100.)), px(100.));
    for height in [300., 500., 630., 800., 1000., 1400.] {
        assert!(menu_height_cap(px(height)) <= px(height * 0.8), "{height}");
    }
}

#[test]
fn a_list_that_goes_on_ends_in_the_middle_of_a_row() {
    assert_eq!([3, 10].map(|rows| rows_in_sight(rows, 10.5)), [3., 10.]);
    assert_eq!([11, 40].map(|rows| rows_in_sight(rows, 10.5)), [10.5, 10.5]);
    // Where there is less room.
    assert_eq!([6.2, 6.7, 0.3].map(|most| rows_in_sight(40, most)), [5.5, 6.5, 1.]);
}

/// Arabic letters reached below the low lines under names, and lost their foot there.
#[test]
fn text_that_is_cut_short_is_cut_at_its_sides() {
    let bounds = Bounds::new(gpui_kit::point(px(10.), px(20.)), gpui_kit::size(px(100.), px(16.)));
    let mask = |mut element: Div| {
        let mut style = gpui_kit::Style::default();
        style.refine(element.style());
        style.overflow_mask(bounds, px(16.)).map(|mask| mask.bounds)
    };
    let cut = mask(div().truncate()).expect("it is cut");
    assert_eq!((cut.left(), cut.right()), (bounds.left(), bounds.right()));
    assert_eq!((cut.top(), cut.bottom()), (px(16.), px(40.)));
    assert_eq!(mask(div().overflow_hidden()), Some(bounds));
    assert_eq!(mask(div()), None);
}

#[gpui_kit::test]
fn an_empty_box_says_what_it_is_for_in_the_language_chosen_since(cx: &mut gpui_kit::TestAppContext) {
    use glint_model::i18n::Language;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};

    struct Boxed(gpui_kit::Entity<InputState>);

    impl Render for Boxed {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Input::new(&self.0)
        }
    }

    let _guard = crate::testing::lock();
    cx.update(crate::testing::init);
    let (mut visual, _) = crate::testing::open_window(cx, |window, cx| {
        let state = cx.new(|cx| text_box(|| crate::t!("Search settings"), window, cx));
        cx.new(|_| Boxed(state))
    });
    let mut says = |language| {
        visual.update(|_, cx| i18n::choose(language, cx));
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            let parts = window.elements();
            parts.iter().find_map(|part| part.placeholder().map(str::to_owned))
        })
    };
    assert_eq!(says(Some(Language::De)).as_deref(), Some("Einstellungen durchsuchen"));
    assert_eq!(says(None).as_deref(), Some("Search settings"));
}

/// A line of a picture was seen under a dialog it had been scrolled out of.
#[gpui_kit::test]
fn nothing_is_drawn_of_what_is_cut_away_whole(cx: &mut gpui_kit::TestAppContext) {
    /// Two boxes in one that is as high as the first is, and ends between two pixels.
    struct Cut;

    impl Render for Cut {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let filled = |color| {
                let fill = div().flex_none().size(px(20.3)).bg(color);
                div().flex_none().size(px(20.3)).overflow_hidden().child(fill)
            };
            div()
                .flex()
                .flex_col()
                .size(px(20.3))
                .overflow_hidden()
                .child(filled(gpui_kit::green()))
                .child(filled(gpui_kit::red()))
        }
    }

    let _guard = crate::testing::lock();
    cx.update(crate::testing::init);
    let (mut visual, _) = crate::testing::open_window(cx, |_, cx| cx.new(|_| Cut));
    let quads = visual.update(|window, _| window.painted_quads());
    let drawn = |color: gpui_kit::Hsla| quads.iter().filter(|quad| quad.background == color.into()).count();
    assert_eq!((drawn(gpui_kit::green()), drawn(gpui_kit::red())), (1, 0));
}

#[test]
fn page_up_and_page_down_turn_pages_only_by_themselves() {
    for (key, page) in [
        ("pageup", Some(Page::Up)),
        ("pagedown", Some(Page::Down)),
        // With Ctrl they go from tab to tab.
        ("ctrl-pagedown", None),
        ("shift-pageup", None),
        ("down", None),
        ("space", None),
    ] {
        let keystroke = gpui_kit::Keystroke::parse(key).expect("a key's name");
        assert_eq!(Page::of(&keystroke), page, "{key}");
    }
}

#[test]
fn page_up_moves_an_offset_toward_the_start_and_page_down_toward_the_end() {
    // GPUI's offsets go below zero as what scrolls moves toward its end.
    assert_eq!(Page::Up.moved(px(-100.), px(30.)), px(-70.));
    assert_eq!(Page::Down.moved(px(-100.), px(30.)), px(-130.));
}

#[test]
fn space_is_a_quarter_rem_a_unit() {
    assert_eq!(space(0.), rems(0.));
    assert_eq!(space(3.), rems(0.75));
    assert_eq!(space(0.5), rems(0.125));
}

#[test]
fn nearly_full_rounds_at_ninety_percent() {
    assert!(!is_nearly_full(0, 0));
    assert!(!is_nearly_full(1000, 106)); // 89.4% -> 89%
    assert!(is_nearly_full(1000, 105)); // 89.5% -> 90%
    assert!(is_nearly_full(1000, 100)); // 90%
    assert!(is_nearly_full(1000, 0));
}

#[test]
fn a_drives_bar_has_the_color_the_theme_has_for_it_or_what_suits_its_place() {
    let mut t = theme::Tokens::dark();
    let fills = |t: &theme::Tokens| [CapacityTone::Quiet, CapacityTone::Accent].map(|tone| tone.fill(t));
    assert_eq!(fills(&t), [t.muted_foreground.opacity(0.7), t.primary]);
    t.drive_bar = Some(gpui_kit::blue());
    assert_eq!(fills(&t), [gpui_kit::blue(); 2]);
}

/// Every icon the views draw.
const ICONS_THE_SKELETON_DRAWS: &[IconName] = &[
    IconName::Activity,
    IconName::AppWindow,
    // The picture preview's: all of it in the pane.
    IconName::Fullscreen,
    // Marks: the note mark, Comment… and Clear marks.
    IconName::StickyNote,
    IconName::MessageSquare,
    IconName::Eraser,
    IconName::Archive,
    IconName::ArchiveRestore,
    IconName::ArrowDown,
    IconName::ArrowDownAZ,
    IconName::ArrowDownLeft,
    IconName::ArrowDownRight,
    IconName::ArrowDownUp,
    IconName::ArrowLeft,
    IconName::ArrowLeftRight,
    IconName::ArrowRight,
    IconName::ArrowRightLeft,
    IconName::ArrowUp,
    IconName::ArrowUpDown,
    IconName::ArrowUpLeft,
    IconName::ArrowUpRight,
    IconName::AudioLines,
    IconName::Binary,
    IconName::BookOpen,
    IconName::Bookmark,
    IconName::BookmarkCheck,
    IconName::Bot,
    IconName::Box,
    IconName::Braces,
    IconName::BringToFront,
    IconName::BrushCleaning,
    IconName::Bubbles,
    IconName::CalendarClock,
    IconName::CalendarDays,
    IconName::Captions,
    IconName::CaseSensitive,
    IconName::Check,
    IconName::ChevronDown,
    IconName::ChevronLeft,
    IconName::ChevronRight,
    IconName::ChevronUp,
    IconName::ChevronsDownUp,
    IconName::ChevronsLeftRight,
    IconName::ChevronsUpDown,
    IconName::Circle,
    IconName::CircleCheck,
    IconName::CircleDot,
    IconName::Clapperboard,
    IconName::ClipboardCopy,
    IconName::ClipboardPaste,
    IconName::ClipboardType,
    IconName::Clock,
    IconName::ClockArrowLeft,
    IconName::Cloud,
    IconName::CloudDownload,
    IconName::CloudOff,
    IconName::CloudRain,
    IconName::CloudUpload,
    IconName::Code,
    IconName::CodeXml,
    IconName::Cog,
    IconName::Columns2,
    IconName::Columns3,
    IconName::Command,
    IconName::Copy,
    IconName::CopyPlus,
    IconName::CornerDownLeft,
    IconName::Cpu,
    IconName::Database,
    IconName::DatabaseBackup,
    IconName::Dices,
    IconName::Disc,
    IconName::Disc3,
    IconName::Download,
    IconName::Ellipsis,
    IconName::Expand,
    IconName::ExternalLink,
    IconName::Eye,
    IconName::EyeOff,
    IconName::File,
    IconName::FileArchive,
    IconName::FileBox,
    IconName::FileBraces,
    IconName::FileCheck,
    IconName::FileClock,
    IconName::FileCode,
    IconName::FileCog,
    IconName::FileDown,
    IconName::FileExclamationPoint,
    IconName::FileHeadphone,
    IconName::FileImage,
    IconName::FileLock,
    IconName::FilePen,
    IconName::FilePenLine,
    IconName::FilePlay,
    IconName::FilePlus,
    IconName::FileSearch,
    IconName::FileSpreadsheet,
    IconName::FileStack,
    IconName::FileText,
    IconName::FileType,
    IconName::FileUp,
    IconName::FileX,
    IconName::Files,
    IconName::Film,
    IconName::FingerprintPattern,
    IconName::Flame,
    IconName::FlameKindling,
    IconName::FlipHorizontal2,
    IconName::Flower2,
    IconName::Folder,
    IconName::FolderCog,
    IconName::FolderInput,
    IconName::FolderLock,
    IconName::FolderOpen,
    IconName::FolderOutput,
    IconName::FolderPlus,
    IconName::FolderSearch,
    IconName::FolderUp,
    IconName::FolderX,
    IconName::Funnel,
    IconName::GitBranch,
    IconName::GitCompareArrows,
    IconName::Globe,
    IconName::GripVertical,
    IconName::HardDrive,
    IconName::Hash,
    IconName::Heart,
    IconName::HeartPulse,
    IconName::Hourglass,
    IconName::House,
    IconName::Image,
    IconName::ImageDown,
    IconName::Images,
    IconName::Info,
    IconName::KeyRound,
    IconName::Keyboard,
    IconName::Languages,
    IconName::Laptop,
    IconName::Layers,
    IconName::LayoutDashboard,
    IconName::LayoutGrid,
    IconName::Leaf,
    IconName::Lightbulb,
    IconName::Link,
    IconName::Link2,
    IconName::List,
    IconName::ListChecks,
    IconName::ListFilter,
    IconName::ListTree,
    IconName::LoaderCircle,
    IconName::Lock,
    IconName::LockOpen,
    IconName::LogOut,
    IconName::Mail,
    IconName::MapPin,
    IconName::Maximize2,
    IconName::MessageSquareWarning,
    IconName::Minimize2,
    IconName::Minus,
    IconName::Monitor,
    IconName::Moon,
    IconName::MountainSnow,
    IconName::MousePointerClick,
    IconName::Move,
    IconName::MoveHorizontal,
    IconName::Music,
    IconName::Network,
    IconName::OctagonAlert,
    IconName::OctagonX,
    IconName::Package,
    IconName::Paintbrush,
    IconName::Palette,
    IconName::PanelLeft,
    IconName::PanelLeftClose,
    IconName::PanelLeftOpen,
    IconName::PanelRight,
    IconName::PanelTop,
    IconName::PanelsTopLeft,
    IconName::Paperclip,
    IconName::Pause,
    IconName::PenLine,
    IconName::Pencil,
    IconName::PencilOff,
    IconName::Pin,
    IconName::PinOff,
    IconName::Pipette,
    IconName::Play,
    IconName::PlugZap,
    IconName::Plus,
    IconName::Power,
    IconName::Presentation,
    IconName::Puzzle,
    IconName::Radar,
    IconName::Rainbow,
    IconName::Redo2,
    IconName::RefreshCw,
    IconName::Regex,
    IconName::Replace,
    IconName::RotateCcw,
    IconName::RotateCcwClock,
    IconName::RotateCcwSquare,
    IconName::RotateCw,
    IconName::RotateCwSquare,
    IconName::Rows3,
    IconName::Save,
    IconName::ScanSearch,
    IconName::ScanText,
    IconName::Scissors,
    IconName::ScrollText,
    IconName::Search,
    IconName::SearchX,
    IconName::Send,
    IconName::Server,
    IconName::Settings,
    IconName::Settings2,
    IconName::Shapes,
    IconName::Share2,
    IconName::Sheet,
    IconName::Shield,
    IconName::ShieldAlert,
    IconName::ShieldCheck,
    IconName::ShieldQuestionMark,
    IconName::ShieldX,
    IconName::Shirt,
    IconName::Sigma,
    IconName::SlidersHorizontal,
    IconName::Smartphone,
    IconName::Snowflake,
    IconName::Sparkles,
    IconName::Square,
    IconName::SquarePlus,
    IconName::SquareTerminal,
    IconName::Stamp,
    IconName::Star,
    IconName::Sticker,
    IconName::Sun,
    IconName::SwatchBook,
    IconName::Table2,
    IconName::Tag,
    IconName::Terminal,
    IconName::TextAlignStart,
    IconName::TextSearch,
    IconName::TextWrap,
    IconName::Thermometer,
    IconName::ToggleLeft,
    IconName::Trash,
    IconName::TrendingUp,
    IconName::TriangleAlert,
    IconName::Type,
    IconName::Undo2,
    IconName::UnfoldVertical,
    IconName::Unplug,
    IconName::Upload,
    IconName::Usb,
    IconName::User,
    IconName::Video,
    IconName::Volume1,
    IconName::Volume2,
    IconName::VolumeX,
    IconName::Wallpaper,
    IconName::WandSparkles,
    IconName::WholeWord,
    IconName::Wifi,
    IconName::Wind,
    IconName::WindowClose,
    IconName::WindowMaximize,
    IconName::WindowMinimize,
    IconName::Wrench,
    IconName::X,
    IconName::Zap,
    IconName::ZoomIn,
    IconName::ZoomOut,
];

#[test]
fn every_icon_the_skeleton_draws_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    // A missing icon draws nothing and says nothing, so each one the views use is checked here: add yours.
    for &name in ICONS_THE_SKELETON_DRAWS {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

#[test]
fn isolate_wraps_only_text_that_starts_right_to_left() {
    let _guard = crate::testing::lock();
    // Arabic and Hebrew names get RLI … PDI.
    assert_eq!(isolate("تقرير الربع 1.pdf"), "\u{2067}تقرير الربع 1.pdf\u{2069}");
    assert_eq!(isolate("קובץ.txt"), "\u{2067}קובץ.txt\u{2069}");
    // Cypriot Syllabary is right to left, as Unicode gives it for its whole range.
    assert_eq!(isolate("𐠀"), "\u{2067}𐠀\u{2069}");
    // A digit or symbol first doesn't decide: the first letter does.
    assert_eq!(isolate("1 - صلاة الفجر.mp3"), "\u{2067}1 - صلاة الفجر.mp3\u{2069}");
    // English, empty, and letterless text are left alone, even with Arabic later.
    assert_eq!(isolate("Quarterly report"), "Quarterly report");
    assert_eq!(isolate("Report تقرير"), "Report تقرير");
    assert_eq!(isolate(""), "");
    assert_eq!(isolate("12345"), "12345");
}

#[test]
fn isolate_name_wraps_a_name_with_right_to_left_letters_anywhere_in_it() {
    // FSI … PDI, whichever letter the name starts with.
    assert_eq!(isolate_name("تقرير.pdf"), "\u{2068}تقرير.pdf\u{2069}");
    assert_eq!(isolate_name("Report تقرير"), "\u{2068}Report تقرير\u{2069}");
    // Left-to-right, empty and letterless names are left alone.
    assert_eq!(isolate_name("report.docx"), "report.docx");
    assert_eq!(isolate_name("12345"), "12345");
    assert_eq!(isolate_name(""), "");
    // A screen reader hears the name without the controls.
    assert_eq!(spoken(isolate_name("تقرير.pdf")), "تقرير.pdf");
}

#[test]
fn rtl_line_sets_a_line_of_counts_from_the_right_when_its_words_are_arabic() {
    // RLE … PDF: the number the line begins with goes to the right with the rest of it.
    assert_eq!(rtl_line("10 ملفات · 8.7 MB"), "\u{202B}10 ملفات · 8.7 MB\u{202C}");
    // English lines, sizes alone and nothing at all are left as they are.
    assert_eq!(rtl_line("6 folders · 15 files · 13 MB"), "6 folders · 15 files · 13 MB");
    assert_eq!(rtl_line("13 MB"), "13 MB");
    assert_eq!(rtl_line(""), "");
}

#[test]
fn code_is_drawn_from_the_left_with_blanks_for_its_tabs() {
    assert_eq!(as_code("\tlet a;"), "    let a;");
    assert_eq!(as_code("// שלום"), "\u{202A}// שלום\u{202C}");
    // Each line has a direction of its own.
    assert_eq!(as_code("a\n# مرحبا"), "\u{202A}a\u{202C}\n\u{202A}# مرحبا\u{202C}");
    assert_eq!(spoken(as_code("// שלום")), "// שלום");
}

#[test]
fn spoken_text_has_no_direction_controls() {
    // What isolate, rtl_line and ltr_unit add comes out; the words stay in their logical order.
    assert_eq!(spoken("\u{2067}تقرير.pdf\u{2069}"), "تقرير.pdf");
    assert_eq!(
        spoken("\u{202B}10 ملفات · \u{202A}8.7 MB\u{202C}\u{202C}"),
        "10 ملفات · 8.7 MB"
    );
    assert_eq!(spoken("\u{200F}Glint متاح"), "Glint متاح");
    // Text without them is the same text, and other invisible characters are not direction controls.
    assert_eq!(spoken("6 folders · 13 MB"), "6 folders · 13 MB");
    assert_eq!(spoken("a\u{200D}b"), "a\u{200D}b");
    assert_eq!(spoken(""), "");
}

#[test]
fn a_label_and_its_value_are_one_name_in_the_interfaces_words() {
    let _guard = crate::testing::lock();
    assert_eq!(label_and_value("Size", "2 KB"), "Size: 2 KB");
    // The words between the two are the catalog's: the pseudo-language brackets them, and the parts stay as given.
    let pseudo = glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
        label_and_value("Size", "{value}")
    });
    assert_eq!(pseudo, "[Size: {value} ·]");
    // The direction controls of drawn text stay out of the name.
    assert_eq!(
        label_and_value("\u{2067}تقرير.pdf\u{2069}", "\u{202A}2 KB\u{202C}"),
        "تقرير.pdf: 2 KB"
    );
}

#[test]
fn back_and_forward_arrows_mirror_in_arabic() {
    // Direction is process-wide state; i18n's own test flips it, so only the English side is asserted
    // here without holding the test lock the view tests use.
    let _guard = crate::testing::lock();
    crate::testing::set_rtl(false);
    assert!(matches!(back_icon(), IconName::ArrowLeft) && matches!(forward_icon(), IconName::ArrowRight));
    crate::testing::set_rtl(true);
    assert!(matches!(back_icon(), IconName::ArrowRight) && matches!(forward_icon(), IconName::ArrowLeft));
    crate::testing::set_rtl(false);
}

#[test]
fn a_rows_end_is_its_left_edge_in_arabic() {
    use gpui_kit::JustifyContent;
    let _guard = crate::testing::lock();
    let packed = || row_start().pack_end().style().justify_content;
    crate::testing::set_rtl(false);
    let english = packed();
    crate::testing::set_rtl(true);
    let arabic = packed();
    crate::testing::set_rtl(false);
    assert_eq!(
        (english, arabic),
        (Some(JustifyContent::End), Some(JustifyContent::Start))
    );
}

/// A picture that owns its tile gives it back when it is replaced or dropped, and nothing else does: a view that
/// forgot to release one kept it in the atlas until the window closed.
#[test]
fn a_picture_lets_go_of_its_tile_when_replaced_or_dropped() {
    let picture_of = || {
        Arc::new(gpui_kit::RenderImage::new(vec![image::Frame::new(
            image::RgbaImage::new(1, 1),
        )]))
    };
    let one = picture_of();
    let two = picture_of();
    let mut picture = Picture::new(one.clone());
    assert!(Arc::ptr_eq(picture.get().expect("held"), &one));
    // Replacing gives the old one back, once.
    picture.set(Some(two.clone()));
    assert!(Arc::ptr_eq(picture.get().expect("held"), &two));
    let returned = RETURNED.with(|returned| std::mem::take(&mut *returned.borrow_mut()));
    assert_eq!(returned.len(), 1);
    assert!(Arc::ptr_eq(&returned[0], &one));
    // Dropping gives the last one back too.
    drop(picture);
    let returned = RETURNED.with(|returned| std::mem::take(&mut *returned.borrow_mut()));
    assert_eq!(returned.len(), 1);
    assert!(Arc::ptr_eq(&returned[0], &two));
}

/// Scrollbars over what they scroll (issue #14). Showing while the pointer moves is the vendored scrollbar's
/// (`docs/gpui/VENDOR.md`), whose own tests no build of Glint runs: these hold it.
/// A list inside one of the kit's scroll areas, as a dialog's list is when the window is too short for the
/// dialog: the area took every turn of the wheel and the list never scrolled.
mod wheel {
    use crate::kit::keeps_wheel;
    use crate::kit::prelude::*;
    use crate::testing;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{InputEvent as _, TestAppContext, VisualTestContext};
    use std::ops::Range;

    /// A dialog's body, 2500 px of it in a window far shorter, with a list of 100 rows 200 px down it.
    struct Body {
        list: UniformListScrollHandle,
        keeps: bool,
    }

    impl Render for Body {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let rows = uniform_list(
                "rows",
                100,
                cx.processor(|_, range: Range<usize>, _, _| {
                    range
                        .map(|row| div().h(px(20.)).child(row.to_string()))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.list)
            .size_full();
            let list = div()
                .id("list")
                .relative()
                .flex_none()
                .h(px(300.))
                .when(self.keeps, |list| list.child(keeps_wheel(&self.list)))
                .child(rows)
                .vertical_scrollbar(&self.list)
                .test_support();
            div().size_full().child(
                div()
                    .id("body")
                    .size_full()
                    .overflow_y_scrollbar()
                    .child(div().flex_none().h(px(200.)))
                    .child(list)
                    .child(div().flex_none().h(px(2000.))),
            )
        }
    }

    struct Shown {
        visual: VisualTestContext,
        list: UniformListScrollHandle,
    }

    fn open(cx: &mut TestAppContext, keeps: bool) -> Shown {
        cx.update(testing::init);
        let list = UniformListScrollHandle::new();
        let body = Body {
            list: list.clone(),
            keeps,
        };
        let (visual, _) = testing::open_window(cx, move |_, cx| cx.new(|_| body));
        let mut shown = Shown { visual, list };
        shown.frames();
        shown
    }

    impl Shown {
        /// Enough frames for a turn of the wheel to glide to its place.
        fn frames(&mut self) {
            for _ in 0..40 {
                self.visual.run_until_parked();
                self.visual.update(TestWindowExt::render_frame);
                self.visual
                    .executor()
                    .advance_clock(std::time::Duration::from_millis(16));
            }
        }

        /// How far down the body the list's top is on screen: less once the body has scrolled.
        fn list_top(&mut self) -> Pixels {
            self.visual.update(|window, _| window.find("list").bounds().top())
        }

        /// How far down the list is scrolled.
        fn scrolled(&self) -> Pixels {
            -self.list.0.borrow().base_handle.offset().y
        }

        /// The wheel turned over the list: three lines is a notch, towards you below zero.
        fn turn(&mut self, lines: f32) {
            let at = self.visual.update(|window, _| window.find("list").bounds().center());
            self.visual.update(|window, cx| {
                window.dispatch_event(
                    ScrollEvent {
                        position: at,
                        delta: ScrollDelta::Lines(point(0., lines)),
                        ..Default::default()
                    }
                    .to_platform_input(),
                    cx,
                );
            });
            self.frames();
        }
    }

    #[gpui_kit::test]
    fn a_list_in_a_scrolling_dialog_keeps_the_wheel_while_it_can_move(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut shown = open(cx, true);
        let top = shown.list_top();
        shown.turn(-3.);
        assert!(shown.scrolled() > px(0.), "the list scrolls");
        assert_eq!(shown.list_top(), top, "and the dialog around it stays");

        // Back up, the list again. At its end, the wheel turned further down is the dialog's.
        shown.turn(3.);
        assert_eq!(shown.scrolled(), px(0.));
        assert_eq!(shown.list_top(), top);
        let end = px(100. * 20. - 300.);
        shown.list.0.borrow().base_handle.set_offset(point(px(0.), -end));
        shown.frames();
        shown.turn(-3.);
        assert_eq!(shown.scrolled(), end);
        assert!(shown.list_top() < top, "the dialog scrolls on from the list's end");
    }

    /// What `keeps_wheel` is for: without it the dialog takes the wheel and the list stays where it is.
    #[gpui_kit::test]
    fn without_it_the_dialog_takes_the_wheel_from_the_list(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut shown = open(cx, false);
        let top = shown.list_top();
        shown.turn(-3.);
        assert_eq!(shown.scrolled(), px(0.));
        assert!(shown.list_top() < top);
    }
}

mod scrollbars {
    use crate::kit::prelude::*;
    use crate::kit::{Textarea, TextareaState};
    use crate::testing;
    use gpui_kit::base::{ScrollbarAxis, ScrollbarMode};
    use gpui_kit::component::{Size, Theme};
    use gpui_kit::test::{TestEventExt as _, TestWindowExt};
    use gpui_kit::{MouseButton, TestAppContext, VisualTestContext};
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A page far taller than its window with its scrollbar, as the lists have theirs, and maybe an element over a
    /// part of it (as a menu or a dialog would be).
    #[derive(Default)]
    struct Long {
        scroll: ScrollHandle,
        /// It is far wider than its window too, and has a bar for that.
        is_wide: bool,
        cover: Option<Bounds<Pixels>>,
        /// The presses that reached the page.
        heard: Rc<RefCell<Vec<MouseButton>>>,
    }

    impl Render for Long {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let cover = self.cover.map(|cover| {
                div()
                    .absolute()
                    .left(cover.left())
                    .top(cover.top())
                    .w(cover.size.width)
                    .h(cover.size.height)
                    .occlude()
            });
            div()
                .id("long")
                .relative()
                .size_full()
                .child(
                    div()
                        .id("long-page")
                        .size_full()
                        .overflow_y_scroll()
                        .when(self.is_wide, StatefulInteractiveElement::overflow_x_scroll)
                        .track_scroll(&self.scroll)
                        .on_any_mouse_down({
                            let heard = self.heard.clone();
                            move |event, _, _| heard.borrow_mut().push(event.button)
                        })
                        .child(div().h(px(5000.)).when(self.is_wide, |page| page.w(px(5000.)))),
                )
                .map(|long| {
                    if self.is_wide {
                        long.scrollbar(&self.scroll, ScrollbarAxis::Both)
                    } else {
                        long.vertical_scrollbar(&self.scroll)
                    }
                })
                .children(cover)
                .test_support()
        }
    }

    struct Page {
        visual: VisualTestContext,
        scroll: ScrollHandle,
        heard: Rc<RefCell<Vec<MouseButton>>>,
    }

    fn open(cx: &mut TestAppContext, mode: ScrollbarMode, cover: Option<Bounds<Pixels>>) -> Page {
        let long = Long {
            cover,
            ..Long::default()
        };
        open_long(cx, mode, long)
    }

    fn open_long(cx: &mut TestAppContext, mode: ScrollbarMode, long: Long) -> Page {
        cx.update(testing::init);
        let (scroll, heard) = (long.scroll.clone(), long.heard.clone());
        let (mut visual, _) = testing::open_window(cx, move |_, cx| cx.new(|_| long));
        visual.update(|_, cx| Theme::set_scrollbar_mode(mode, cx));
        let mut page = Page { visual, scroll, heard };
        page.frame();
        page
    }

    impl Page {
        fn frame(&mut self) {
            self.visual.run_until_parked();
            self.visual.update(TestWindowExt::render_frame);
        }

        /// Has it read from right to left, as in Arabic.
        fn mirror(&mut self) {
            testing::mirror(&mut self.visual, true);
            self.frame();
        }

        fn area(&mut self) -> Bounds<Pixels> {
            self.visual.update(|window, _| window.find("long").bounds())
        }

        /// A point on the bar's track, far below the thumb of a page at its top.
        fn track(&mut self) -> Point<Pixels> {
            let area = self.area();
            testing::on_scrollbar(area, area.size.height - px(30.))
        }

        fn move_to(&mut self, at: Point<Pixels>) {
            self.visual.update(|window, cx| window.pointer_move(at, None, cx));
            self.frame();
        }

        fn press(&mut self, at: Point<Pixels>) {
            self.press_with(MouseButton::Left, at);
        }

        fn press_with(&mut self, button: MouseButton, at: Point<Pixels>) {
            self.visual.update(|window, cx| window.pointer_down(at, button, cx));
            self.frame();
            self.visual.update(|window, cx| window.pointer_up(at, button, cx));
            self.frame();
        }

        /// How far down the page is scrolled.
        fn top(&self) -> Pixels {
            -self.scroll.offset().y
        }

        /// The presses that reached the page since the last look.
        fn heard(&self) -> Vec<MouseButton> {
            self.heard.take()
        }
    }

    #[gpui_kit::test]
    fn a_scrollbar_lies_over_its_area_and_takes_a_press_at_the_areas_edge(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut page = open(cx, ScrollbarMode::Always, None);
        let track = page.track();
        page.press(track);
        assert!(page.top() > px(1000.), "{:?}", page.top());
        // The press was the bar's alone.
        assert_eq!(page.heard(), vec![]);
    }

    #[gpui_kit::test]
    fn a_scrollbar_leaves_the_right_and_the_middle_button_to_what_is_under_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut page = open(cx, ScrollbarMode::Always, None);
        let track = page.track();
        for button in [MouseButton::Right, MouseButton::Middle] {
            page.press_with(button, track);
            assert_eq!(page.top(), px(0.), "{button:?}");
            assert_eq!(page.heard(), vec![button], "{button:?}");
        }
    }

    #[gpui_kit::test]
    fn a_scrollbar_that_hides_shows_while_the_pointer_moves_over_its_area(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut page = open(cx, ScrollbarMode::Scrolling, None);
        let (track, middle) = (page.track(), page.area().center());
        // Hidden, the bar takes no press.
        page.press(track);
        assert_eq!(page.top(), px(0.));
        // The pointer moves over the page, away from the bar: it shows, and its track takes a press.
        page.move_to(middle);
        page.press(track);
        assert!(page.top() > px(1000.), "{:?}", page.top());
    }

    #[gpui_kit::test]
    fn the_pointer_moving_over_an_element_above_the_area_leaves_the_scrollbar_hidden(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let cover = Bounds::new(point(px(100.), px(100.)), size(px(300.), px(200.)));
        let mut page = open(cx, ScrollbarMode::Scrolling, Some(cover));
        let track = page.track();
        page.move_to(cover.center());
        page.press(track);
        assert_eq!(page.top(), px(0.));
    }

    #[gpui_kit::test]
    fn a_scrollbar_shown_on_hover_waits_for_the_pointer_on_its_track(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut page = open(cx, ScrollbarMode::Hover, None);
        let (track, middle) = (page.track(), page.area().center());
        page.move_to(middle);
        page.press(track);
        assert_eq!(page.top(), px(0.));
        page.move_to(track);
        page.press(track);
        assert!(page.top() > px(1000.), "{:?}", page.top());
    }

    #[gpui_kit::test]
    fn in_arabic_a_scrollbar_is_at_the_left_edge_of_its_area(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut page = open(cx, ScrollbarMode::Always, None);
        let where_it_was = page.track();
        page.mirror();
        page.press(where_it_was);
        assert_eq!((page.top(), page.heard()), (px(0.), vec![MouseButton::Left]));
        let track = page.track();
        page.press(track);
        assert!(page.top() > px(1000.), "{:?}", page.top());
        assert_eq!(page.heard(), vec![]);
        testing::set_rtl(false);
    }

    #[gpui_kit::test]
    fn a_scrollbar_that_hides_shows_at_the_left_in_arabic(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut page = open(cx, ScrollbarMode::Scrolling, None);
        page.mirror();
        let (track, middle) = (page.track(), page.area().center());
        page.press(track);
        assert_eq!(page.top(), px(0.));
        page.move_to(middle);
        page.press(track);
        assert!(page.top() > px(1000.), "{:?}", page.top());
        testing::set_rtl(false);
    }

    #[gpui_kit::test]
    fn the_thumb_is_dragged_at_the_side_where_the_bar_is(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut page = open(cx, ScrollbarMode::Always, None);
        for is_rtl in [false, true] {
            if is_rtl {
                page.mirror();
            }
            let (area, across) = (page.area(), page.track().x);
            let thumb = point(across, area.top() + px(20.));
            // Half of the way that the thumb has, which is as long as what is in sight is of the page.
            let way = area.size.height - area.size.height * (area.size.height / px(5000.));
            let middle = thumb + point(area.size.width / 2. - across, way / 2.);
            page.visual.update(|window, cx| window.drag(thumb, middle, cx));
            page.frame();
            let half = page.scroll.max_offset().y / 2.;
            assert!(
                (page.top() - half).abs() < px(1.),
                "{is_rtl}: {:?} {half:?}",
                page.top()
            );
            // And back.
            page.visual
                .update(|window, cx| window.drag(point(across, middle.y), thumb, cx));
            page.frame();
            assert_eq!(page.top(), px(0.), "{is_rtl}");
            assert_eq!(page.heard(), vec![], "{is_rtl}");
        }
        testing::set_rtl(false);
    }

    /// Bug: the thumb is a little in from the edge, and what was beside it there was the track's: a press at the edge of
    /// a maximized window, where the pointer can go no further, dragged nothing.
    #[gpui_kit::test]
    fn the_thumb_is_dragged_from_the_very_edge_too(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let long = Long {
            is_wide: true,
            ..Long::default()
        };
        let mut page = open_long(cx, ScrollbarMode::Always, long);
        for is_rtl in [false, true] {
            if is_rtl {
                page.mirror();
            }
            let area = page.area();
            let edge = if is_rtl { area.left() } else { area.right() - px(1.) };
            let beside = point(edge, area.top() + px(20.));
            let below = point(area.left() + px(40.), area.bottom() - px(1.));
            for (from, way) in [(beside, point(px(0.), px(100.))), (below, point(px(100.), px(0.)))] {
                page.visual.update(|window, cx| window.drag(from, from + way, cx));
                page.frame();
            }
            let at = page.scroll.offset();
            assert!(at.x < px(-100.) && at.y < px(-100.), "{is_rtl}: {at:?}");
            assert_eq!(page.heard(), vec![], "{is_rtl}");
            page.scroll.set_offset(Point::default());
            page.frame();
        }
        testing::set_rtl(false);
    }

    /// The corner under both bars is the vertical one's, and the other ends or begins before it.
    #[gpui_kit::test]
    fn the_bar_below_leaves_the_corner_to_the_one_beside(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let long = Long {
            is_wide: true,
            ..Long::default()
        };
        let mut page = open_long(cx, ScrollbarMode::Always, long);
        for is_rtl in [false, true] {
            if is_rtl {
                page.mirror();
            }
            let (area, across) = (page.area(), page.track().x);
            let below = area.bottom() - px(5.);
            let (most, corner) = (page.scroll.max_offset(), point(across, below));
            page.press(corner);
            assert_eq!(page.scroll.offset(), point(px(0.), -most.y), "{is_rtl}");
            // Its thumb begins at the left edge in English, and beside the corner in Arabic. A press there is on it, and
            // scrolls nothing.
            let corner = px(16.);
            let begins = area.left() + if is_rtl { corner } else { px(0.) };
            page.press(point(begins + px(6.), below));
            assert_eq!(page.scroll.offset(), point(px(0.), -most.y), "{is_rtl}");
            // The end of its track, and the start.
            let ends = area.right() - if is_rtl { px(0.) } else { corner };
            page.press(point(ends - px(2.), below));
            assert_eq!(page.scroll.offset(), point(-most.x, -most.y), "{is_rtl}");
            page.press(point(begins + px(2.), below));
            assert_eq!(page.scroll.offset(), point(px(0.), -most.y), "{is_rtl}");
            assert_eq!(page.heard(), vec![], "{is_rtl}");
            page.scroll.set_offset(Point::default());
            page.frame();
        }
        testing::set_rtl(false);
    }

    /// A box for a text of several lines, of a size.
    struct TextBox(Entity<TextareaState>, Size);

    impl Render for TextBox {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(Textarea::new(&self.0).with_size(self.1))
        }
    }

    /// Where its lines are, and how far they are scrolled.
    fn lines_of(text: &Entity<TextBox>, visual: &mut VisualTestContext) -> (Bounds<Pixels>, Pixels) {
        testing::frames(visual);
        text.read_with(visual, |text, cx| {
            let text = text.0.read(cx);
            (text.input_bounds(), text.scroll_offset().y)
        })
    }

    /// The lines begin at the left in every language, so in Arabic they begin beside the scrollbar.
    #[gpui_kit::test]
    fn a_text_box_has_its_lines_beside_a_scrollbar_at_the_left(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, text) = testing::open_window(cx, |window, cx| {
            let lines = "a line\n".repeat(100);
            let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).default_value(lines));
            cx.new(|_| TextBox(state, Size::Medium))
        });
        visual.update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
        let (in_english, _) = lines_of(&text, &mut visual);
        testing::mirror(&mut visual, true);
        let (lines, top) = lines_of(&text, &mut visual);
        assert_eq!((lines.left(), top), (in_english.left() + px(6.), px(0.)));
        assert_eq!(lines.right(), in_english.right());
        let area = Bounds::from_corners(point(px(1.), lines.top()), lines.bottom_right());
        testing::press_at(&mut visual, testing::on_scrollbar(area, area.size.height - px(5.)), 1);
        let (_, down) = lines_of(&text, &mut visual);
        assert!(down < px(-1000.), "{down:?}");
        testing::set_rtl(false);
    }

    /// Bug: with that room, an ordinary name was too long for one line of the box on its tile.
    #[gpui_kit::test]
    fn the_box_on_a_tile_has_room_for_a_scrollbar_only_once_it_scrolls(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, text) = testing::open_window(cx, |window, cx| {
            let state = cx.new(|cx| {
                TextareaState::new(window, cx)
                    .auto_grow(1, 2)
                    .default_value("two\nlines")
            });
            cx.new(|_| TextBox(state, Size::XSmall))
        });
        let (in_english, _) = lines_of(&text, &mut visual);
        testing::mirror(&mut visual, true);
        assert_eq!(lines_of(&text, &mut visual).0, in_english);
        visual.update(|window, cx| {
            let state = text.read(cx).0.clone();
            state.update(cx, |state, cx| state.set_value("one\nmore\nline", window, cx));
        });
        assert_eq!(lines_of(&text, &mut visual).0.left(), in_english.left() + px(12.));
        testing::set_rtl(false);
    }
}

/// A box for a line of text takes the keyboard wherever it is pressed.
mod boxes {
    use crate::kit::prelude::*;
    use crate::testing;
    use gpui_kit::component::input::{InputContextMenuCapabilities, set_context_menu};
    use gpui_kit::component::native_menu::NativeMenu;
    use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext};
    use std::cell::RefCell;

    /// A box with an icon before its text.
    struct LineBox(Entity<InputState>);

    impl Render for LineBox {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let line = Input::new(&self.0).prefix(icon(IconName::Search));
            let around = div().id("around").w(px(200.)).child(line).test_support();
            div().size_full().child(around)
        }
    }

    /// A place in the box, by its name.
    type Spot = (&'static str, Point<Pixels>);

    /// A window with a box, and the places in the box that are beside its text.
    fn open(cx: &mut TestAppContext) -> (VisualTestContext, Entity<LineBox>, [Spot; 5]) {
        let (mut visual, text) = testing::open_window(cx, |window, cx| {
            let state = cx.new(|cx| InputState::new(window, cx));
            cx.new(|_| LineBox(state))
        });
        testing::frames(&mut visual);
        let around = testing::bounds_of(&mut visual, "around");
        let line = text.read_with(&visual, |text, cx| text.0.read(cx).input_bounds());
        let (across, down) = (line.center().x, around.center().y);
        let beside = [
            ("over the text", point(across, around.top() + px(2.))),
            ("under it", point(across, around.bottom() - px(2.))),
            ("before the icon", point(around.left() + px(3.), down)),
            ("on the icon", point((around.left() + line.left()) / 2., down)),
            ("after the text", point(around.right() - px(3.), down)),
        ];
        for (place, at) in beside {
            assert!(
                around.contains(&at) && !line.contains(&at),
                "{place}: {at:?} in {around:?}, {line:?}"
            );
        }
        (visual, text, beside)
    }

    /// Bug: a press there drew the box as the one that has the keyboard, and what was typed then went nowhere.
    #[gpui_kit::test]
    fn a_press_beside_the_text_of_a_box_gives_it_the_keyboard(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, text, beside) = open(cx);
        for (place, at) in beside {
            visual.update(|window, cx| {
                text.read(cx).0.clone().update(cx, |line, cx| line.clean(window, cx));
                window.blur(cx);
            });
            testing::press_at(&mut visual, at, 1);
            visual.simulate_input("typed");
            let typed = text.read_with(&visual, |text, cx| text.0.read(cx).value());
            assert_eq!(typed, "typed", "{place}");
        }
    }

    thread_local! {
        /// Whether Copy was on, for each menu that a box asked for.
        static ASKED: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
    }

    /// Issue #186: with the right button a press there took the keyboard from the text, and no menu opened.
    #[gpui_kit::test]
    fn a_right_click_beside_the_text_of_a_box_opens_its_menu(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(|cx| {
            testing::init(cx);
            let asked = |can: InputContextMenuCapabilities| {
                ASKED.with_borrow_mut(|asked| asked.push(can.is_copyable()));
                NativeMenu::new()
            };
            set_context_menu(asked, cx);
        });
        let (mut visual, text, beside) = open(cx);
        for (place, at) in beside {
            visual.update(|window, cx| {
                text.read(cx).0.clone().update(cx, |line, cx| {
                    line.set_value("name", window, cx);
                    line.set_selected_range(0..4, cx);
                    line.focus(window, cx);
                });
            });
            visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
            visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
            visual.run_until_parked();
            assert_eq!(ASKED.take(), [true], "{place}: one menu, with Copy");
            // The name is still selected, and has the keyboard.
            visual.simulate_input("typed");
            let typed = text.read_with(&visual, |text, cx| text.0.read(cx).value());
            assert_eq!(typed, "typed", "{place}");
        }
    }
}

/// A line of text is whole, or has a tooltip with all of it.
mod lines {
    use crate::kit::prelude::*;
    use crate::kit::{breaks_at_folders, first_lines_with, one_line_with};
    use crate::testing;
    use glint_model::cut::Cut as _;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Duration;

    type Asked = Rc<RefCell<Vec<SharedString>>>;

    /// The pointer stays on the middle of the box until a tooltip would be there.
    fn rest_on(visual: &mut VisualTestContext, id: &'static str) {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.hover(id, cx);
        });
        visual.executor().advance_clock(Duration::from_secs(1));
        visual.run_until_parked();
    }

    /// The same words in a box too narrow for them and in one that takes their width, and words in two lines of their
    /// own, each with the texts its tooltip was asked for.
    #[derive(Clone, Default)]
    struct Lines {
        narrow: Asked,
        wide: Asked,
        broken: Asked,
    }

    impl Render for Lines {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let line = |id: &'static str, text: &'static str, asked: &Asked| {
                let asked = asked.clone();
                let drawn = one_line_with("line", text.into(), move |text, _, cx| {
                    asked.borrow_mut().push(text);
                    cx.new(|_| EmptyView).into()
                });
                div().id(id).child(drawn).test_support()
            };
            div()
                .flex()
                .flex_col()
                .items_start()
                .child(line("narrow", "Some words in a line", &self.narrow).w(px(60.)))
                .child(line("wide", "Some words in a line", &self.wide))
                .child(line("broken", "Some words\r\nin two lines", &self.broken))
        }
    }

    #[gpui_kit::test]
    fn a_long_path_goes_on_in_the_next_row_with_a_folder(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let visual = cx.add_empty_window();
        let mut rows = |text: SharedString| {
            visual.update(|window, _| {
                let run = window.text_style().to_run(text.len());
                let lines = window
                    .text_system()
                    .shape_text(text.clone(), px(10.), &[run], Some(px(120.)), None)
                    .expect("the text can be laid out");
                let line = lines.first().expect("one line");
                let ends = line.wrap_boundaries().iter().map(|end| {
                    let glyphs = &line.runs()[end.run_ix].glyphs;
                    glyphs[end.glyph_ix].index
                });
                let mut from = 0;
                let rows = ends.chain([text.len()]).map(|end| {
                    let row = text.cut(from..end).to_owned();
                    from = end;
                    row
                });
                rows.collect::<Vec<_>>()
            })
        };
        let path = r"C:\Users\Someone\Documents\Letters\Old";
        let broken = rows(breaks_at_folders(path.into()));
        assert!(broken.len() > 2, "{broken:?}");
        let (_, ended) = broken.split_last().expect("the last row");
        for row in ended {
            assert!(row.ends_with("\\\u{200B}"), "{broken:?}");
        }
        assert_eq!(broken.concat().replace('\u{200B}', ""), path);
        assert_eq!(breaks_at_folders("Copied 2 items".into()), "Copied 2 items");
        // A row that has room for one or both of the backslashes before a server's name ends before them.
        let share = r"They are now in \\server\Letters";
        let whole = rows(breaks_at_folders(share.into()));
        assert!(
            whole.iter().any(|row| row.starts_with("\\\u{2060}\\server")),
            "{whole:?}"
        );
        assert_eq!(whole.concat().replace(['\u{200B}', '\u{2060}'], ""), share);
    }

    #[gpui_kit::test]
    fn only_a_line_that_is_not_drawn_as_it_is_has_a_tooltip(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let lines = Lines::default();
        let shown = lines.clone();
        let (mut visual, _) = testing::open_window(cx, move |_, cx| cx.new(|_| shown));
        for id in ["narrow", "wide", "broken"] {
            rest_on(&mut visual, id);
        }
        assert_eq!(*lines.narrow.borrow(), ["Some words in a line"], "all of it");
        assert_eq!(lines.wide.borrow().len(), 0, "{:?}", lines.wide.borrow());
        assert_eq!(*lines.broken.borrow(), ["Some words\r\nin two lines"], "with its lines");
        let height = |id| visual.update(|window, _| window.find(id).bounds().size.height);
        let [wide, broken] = ["wide", "broken"].map(height);
        assert_eq!(broken, wide, "drawn on one line");
    }

    const THREE: &str = "Words in\r\nthree lines\r\nthat end at a break\n";

    /// Words in three lines of their own: in a box that takes their width, in one that is too narrow for the third, and
    /// two of them only. Each has the texts its tooltip was asked for.
    #[derive(Clone, Default)]
    struct FirstLines {
        all: Asked,
        narrow: Asked,
        two: Asked,
    }

    impl Render for FirstLines {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let lines = |id: &'static str, most: usize, asked: &Asked| {
                let asked = asked.clone();
                let drawn = first_lines_with("lines", THREE.into(), most, move |text, _, cx| {
                    asked.borrow_mut().push(text);
                    cx.new(|_| EmptyView).into()
                });
                div().id(id).line_height(px(20.)).child(drawn).test_support()
            };
            div()
                .flex()
                .flex_col()
                .items_start()
                .child(lines("all", 3, &self.all))
                .child(lines("narrow", 3, &self.narrow).w(px(120.)))
                .child(lines("two", 2, &self.two))
        }
    }

    #[gpui_kit::test]
    fn lines_have_a_tooltip_when_one_of_them_is_cut_or_not_there(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let lines = FirstLines::default();
        let shown = lines.clone();
        let (mut visual, _) = testing::open_window(cx, move |_, cx| cx.new(|_| shown));
        for (id, height) in [("all", 60.), ("narrow", 60.), ("two", 40.)] {
            // On the second line, which is whole in each.
            rest_on(&mut visual, id);
            let drawn = visual.update(|window, _| window.find(id).bounds().size.height);
            assert_eq!(drawn, px(height), "{id}");
        }
        assert_eq!(lines.all.borrow().len(), 0, "{:?}", lines.all.borrow());
        assert_eq!(*lines.narrow.borrow(), [THREE]);
        assert_eq!(*lines.two.borrow(), [THREE]);
    }
}

/// A text box in a line that reads from the right: what is typed starts at the right, and what stands before it is
/// there too. The kit's box is a vendored one: this holds what was changed in it.
mod a_box_reads_as_its_line_does {
    use super::*;
    use crate::testing;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
    use gpui_kit::{Entity, TestAppContext};

    struct Search(Entity<InputState>);

    impl Render for Search {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let mark = div().id("before").test_support().size_4();
            let after = div().id("after").test_support().size_4();
            let input = Input::new(&self.0).aria_label("Find").prefix(mark).suffix(after);
            div().w(px(300.)).text_start().child(input)
        }
    }

    /// Where what stands before the text, the text and what stands after it are, by their middles.
    fn places(cx: &mut TestAppContext, rtl: bool) -> [Pixels; 3] {
        testing::set_rtl(rtl);
        let (mut visual, _) = testing::open_window(cx, |window, cx| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("ابحث…"));
            cx.new(|_| Search(input))
        });
        let places = visual.update(|window, cx| {
            window.render_frame(cx);
            let text = window.find_by_label("Find").bounds().center().x;
            [
                window.find("before").bounds().center().x,
                text,
                window.find("after").bounds().center().x,
            ]
        });
        testing::set_rtl(false);
        places
    }

    #[gpui_kit::test]
    fn from_the_left_and_from_the_right(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let [before, text, after] = places(cx, false);
        assert!(before < text && text < after, "{before} {text} {after}");
        let [before, text, after] = places(cx, true);
        assert!(before > text && text > after, "{before} {text} {after}");
    }
}

/// The controls that set the direction of a drawn text never get into an element's name or description. GPUI is a
/// vendored one: this holds what was changed in it.
mod names_have_no_direction_controls {
    use super::*;
    use crate::testing;
    use gpui_kit::TestAppContext;
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt};

    struct Named;

    impl Render for Named {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let drawn = "\u{202B}3 ملفات · \u{202A}1.5 KB\u{202C}\u{202C}";
            div()
                .child(div().id("size").aria_label(drawn).test_support())
                .child(Button::new("button").label("x").accessibility_label(drawn))
                .child(div().id("line").aria_label("\u{200F}Glint متاح").test_support())
        }
    }

    #[gpui_kit::test]
    fn in_an_element_and_in_a_button(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Named));
        visual.update(|window, cx| {
            window.render_frame(cx);
            assert_eq!(window.find_all_by_label("3 ملفات · 1.5 KB").len(), 2);
            assert_eq!(window.find_all_by_label("Glint متاح").len(), 1);
        });
    }
}

/// Tab led to what was far under the edge, and nobody saw where the keyboard was.
#[gpui_kit::test]
fn a_list_goes_along_with_the_keyboard(cx: &mut gpui_kit::TestAppContext) {
    /// Twenty rows of 40 pixels in a list of 200, under a button of its own.
    struct Rows {
        scroll: ScrollHandle,
        over: FocusHandle,
        each: Vec<FocusHandle>,
    }

    impl Render for Rows {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let row = |(nth, handle): (usize, &FocusHandle)| {
                div()
                    .id(("row", nth))
                    .track_focus(handle)
                    .flex_none()
                    .h(px(40.))
                    .w_full()
            };
            let rows = self.each.iter().enumerate().map(row);
            let list = col()
                .id("rows")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .children(rows);
            col()
                .w(px(300.))
                .h(px(240.))
                .child(div().id("over").track_focus(&self.over).flex_none().h(px(40.)).w_full())
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(follows_keyboard(&self.scroll, cx.entity_id(), list)),
                )
        }
    }

    let _guard = crate::testing::lock();
    cx.update(crate::testing::init);
    let (mut visual, view) = crate::testing::open_window(cx, |_, cx| {
        let stop = |cx: &mut Context<Rows>| cx.focus_handle().tab_stop(true);
        cx.new(|cx| Rows {
            scroll: ScrollHandle::new(),
            over: stop(cx),
            each: (0..20).map(|_| stop(cx)).collect(),
        })
    });
    let frames = |visual: &mut gpui_kit::VisualTestContext| crate::testing::frames(visual);
    let at = |visual: &mut gpui_kit::VisualTestContext| view.read_with(visual, |view, _| -view.scroll.offset().y);
    let gives = |visual: &mut gpui_kit::VisualTestContext, nth: Option<usize>| {
        visual.update(|window, cx| {
            let handle = view.read_with(cx, |view, _| nth.map_or(&view.over, |nth| &view.each[nth]).clone());
            handle.focus(window, cx);
        });
        crate::testing::frames(visual);
    };
    // A press leaves what is pressed where it is.
    crate::testing::press_at(&mut visual, gpui_kit::point(px(20.), px(20.)), 1);
    gives(&mut visual, Some(4));
    assert_eq!(at(&mut visual), px(0.));
    // The keyboard: all of the row shows, and a little round it.
    crate::testing::press(&mut visual, "tab");
    frames(&mut visual);
    let focused = |visual: &mut gpui_kit::VisualTestContext| {
        visual.update(|window, cx| view.read(cx).each.iter().position(|row| row.is_focused(window)))
    };
    assert_eq!(focused(&mut visual), Some(5));
    assert_eq!(at(&mut visual), px(48.));
    gives(&mut visual, Some(19));
    assert_eq!(at(&mut visual), px(600.), "there is no more under it");
    gives(&mut visual, Some(3));
    assert_eq!(at(&mut visual), px(112.));
    // Whoever scrolls on is let go, and what is beside the list is no reason to scroll it.
    view.read_with(&visual, |view, _| {
        view.scroll.set_offset(gpui_kit::point(px(0.), px(-400.)));
    });
    visual.update(|window, _| window.refresh());
    frames(&mut visual);
    assert_eq!(at(&mut visual), px(400.));
    gives(&mut visual, None);
    assert_eq!(at(&mut visual), px(400.));
}

/// Text in several rows, as the vendored GPUI draws it.
mod rows_of_text {
    use crate::kit::prelude::*;
    use crate::testing;
    use glint_model::num::nearest_f32;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{HighlightStyle, StrikethroughStyle, TestAppContext, TextAlign, TextLayout, UnderlineStyle};
    use std::time::Duration;

    const WORDS: &str = "one two three four five six seven eight nine ten";

    /// The words in a box that is too narrow for them, all in one style.
    struct Words {
        align: TextAlign,
        style: HighlightStyle,
        drawn: TextLayout,
    }

    impl Render for Words {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let text = StyledText::new(WORDS).with_highlights([(0..WORDS.len(), self.style)]);
            self.drawn = text.layout().clone();
            let words = div().w(px(100.)).text_size(px(10.)).child(text);
            match self.align {
                TextAlign::Left => words.text_left(),
                TextAlign::Center => words.text_center(),
                TextAlign::Right => words.text_right(),
            }
        }
    }

    /// The space at which a row was broken took room at its end, so rows at the right had a ragged edge. What was drawn
    /// under them, through them or behind them went on in the next row from the box's left edge.
    #[gpui_kit::test]
    fn each_row_and_what_is_drawn_with_it_stands_where_its_words_do(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, view) = testing::open_window(cx, |_, cx| {
            cx.new(|_| Words {
                align: TextAlign::Left,
                style: HighlightStyle::default(),
                drawn: TextLayout::default(),
            })
        });
        let under = HighlightStyle {
            underline: Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        let through = HighlightStyle {
            strikethrough: Some(StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            ..Default::default()
        };
        let behind = HighlightStyle {
            background_color: Some(red()),
            ..Default::default()
        };
        for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
            for style in [under, through, behind] {
                view.update(&mut visual, |view, cx| {
                    (view.align, view.style) = (align, style);
                    cx.notify();
                });
                testing::frames(&mut visual);
                let drawn = view.read_with(&visual, |view, _| view.drawn.clone());
                let wrapped = drawn.wrapped_text();
                let rows = Vec::from_iter(wrapped.lines().map(str::trim_end));
                assert_eq!(rows, ["one two three", "four five six", "seven eight", "nine ten"]);
                let left = drawn.bounds().left();
                let spans = visual.update(|window, _| {
                    let scale = window.scale_factor();
                    let lines = window.painted_underlines().into_iter().map(|line| line.bounds);
                    let quads = window.painted_quads().into_iter();
                    let filled = quads.filter(|quad| quad.background == red().into());
                    let all = lines.chain(filled.map(|quad| quad.bounds));
                    let spans = all.map(|bounds| {
                        let side = |x: ScaledPixels| px(x.0 / scale) - left;
                        (side(bounds.left()), side(bounds.right()))
                    });
                    Vec::from_iter(spans)
                });
                let expected = rows.iter().map(|row| {
                    let width = px(nearest_f32(row.len()) * 6.);
                    let free = px(100.) - width;
                    let begin = match align {
                        TextAlign::Left => px(0.),
                        TextAlign::Center => free / 2.,
                        TextAlign::Right => free,
                    };
                    (begin, begin + width)
                });
                assert_eq!(spans, Vec::from_iter(expected), "{align:?} {style:?}");
            }
        }
    }

    /// Something with a long tooltip.
    struct Hinted;

    impl Render for Hinted {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let hint = SharedString::from(WORDS.repeat(5));
            div()
                .id("hinted")
                .size(px(40.))
                .tooltip(move |window, cx| tooltip(hint.clone(), window, cx))
                .test_support()
        }
    }

    /// It was one line, which ended beyond the window's edge.
    #[gpui_kit::test]
    fn a_long_tooltip_has_several_rows_and_fits_into_the_window(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, _) = testing::open_window(cx, |_, cx| cx.new(|_| Hinted));
        for (window_width, widest) in [(px(1200.), px(500.)), (px(300.), px(280.))] {
            visual.simulate_resize(size(window_width, px(600.)));
            visual.simulate_mouse_move(point(px(200.), px(300.)), None, Modifiers::default());
            testing::frames(&mut visual);
            let quads = visual.update(|window, _| window.painted_quads().len());
            visual.update(|window, cx| window.hover("hinted", cx));
            visual.executor().advance_clock(Duration::from_secs(1));
            testing::frames(&mut visual);
            let hint = visual.update(|window, _| {
                let scale = window.scale_factor();
                let hint = window.painted_quads().into_iter().skip(quads).map(|quad| quad.bounds);
                hint.reduce(|all, one| all.union(&one))
                    .map(|bounds| bounds.map(|value| px(value.0 / scale)))
            });
            let hint = hint.expect("the tooltip is there");
            assert!((widest / 2.0..=widest).contains(&hint.size.width), "{hint:?}");
            assert!(hint.right() <= window_width, "{hint:?} in {window_width:?}");
            assert!(hint.size.height > px(60.), "several rows: {hint:?}");
        }
    }
}

/// Hover styles that come and go, as those of options of which the chosen one has none.
mod hover_styles {
    use crate::kit::prelude::*;
    use crate::testing;
    use gpui_kit::TestAppContext;

    /// Two options side by side. The one that isn't chosen is red under the pointer, and so is the line under its word.
    struct Options {
        chosen: usize,
    }

    impl Render for Options {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let option = |place: usize| {
                let option = div().id(place).size(px(40.)).underline().child("one").test_support();
                if place == self.chosen {
                    option
                } else {
                    option.hover(|style| style.text_color(red()))
                }
            };
            div().flex().child(option(0)).child(option(1))
        }
    }

    /// The option chosen under the pointer has no hover style any more, and noted nothing when the pointer went on to
    /// another. Once that one was chosen, it was drawn as hovered until the pointer moved again.
    #[gpui_kit::test]
    fn an_option_that_the_pointer_has_left_is_not_drawn_as_hovered(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, view) = testing::open_window(cx, |_, cx| cx.new(|_| Options { chosen: 1 }));
        let mut hovered = Vec::new();
        for (over, chosen) in [(0, 1), (0, 0), (1, 0), (1, 1), (0, 1)] {
            let at = testing::by_id(&mut visual, over).bounds().center();
            visual.simulate_mouse_move(at, None, Modifiers::default());
            testing::frames(&mut visual);
            view.update(&mut visual, |view, cx| {
                view.chosen = chosen;
                cx.notify();
            });
            testing::frames(&mut visual);
            let lines = visual.update(|window, _| window.painted_underlines());
            hovered.push(lines.iter().filter(|line| line.color == red()).count());
        }
        assert_eq!(hovered, [1, 0, 1, 0, 1]);
    }
}

/// A right-click for a button's menu took the keyboard from the files, and so did a press on a button that is off.
#[gpui_kit::test]
fn a_press_on_a_button_leaves_the_keyboard_where_it_is(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::{Modifiers, MouseButton};

    struct Beside {
        files: FocusHandle,
    }
    impl Render for Beside {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            col()
                .size_full()
                .child(div().id("files").track_focus(&self.files).h(px(100.)).w_full())
                .child(Button::new("on").label("On").on_click(|_, _, _| {}))
                .child(Button::new("off").label("Off").disabled(true))
        }
    }

    let _guard = crate::testing::lock();
    cx.update(crate::testing::init);
    let (mut visual, view) = crate::testing::open_window(cx, |_, cx| {
        cx.new(|cx| Beside {
            files: cx.focus_handle(),
        })
    });
    visual.update(|window, cx| view.read(cx).files.clone().focus(window, cx));
    for id in ["on", "off"] {
        let at = crate::testing::bounds_of(&mut visual, id).center();
        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            visual.simulate_mouse_down(at, button, Modifiers::default());
            visual.simulate_mouse_up(at, button, Modifiers::default());
            let has_it = visual.update(|window, cx| view.read(cx).files.is_focused(window));
            assert!(has_it, "{button:?} on the button that is {id}");
        }
    }
}

/// The kit's own button, whose icon came after the label in Arabic.
#[gpui_kit::test]
fn a_button_is_read_from_the_side_that_its_text_is_read_from(cx: &mut gpui_kit::TestAppContext) {
    struct Reads {
        is_from_right: bool,
    }
    impl Render for Reads {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let button = Button::new("both")
                .child(div().id("first").size(px(10.)).test_support())
                .child(div().id("second").size(px(10.)).test_support());
            let row = div().size_full().child(button);
            if self.is_from_right { row.text_right() } else { row }
        }
    }

    let _guard = crate::testing::lock();
    cx.update(crate::testing::init);
    for is_from_right in [false, true] {
        let (_, visual) = cx.add_window_view(|_, _| Reads { is_from_right });
        let mut left = |id| crate::testing::bounds_of(visual, id).left();
        assert_eq!(left("second") < left("first"), is_from_right);
    }
}
