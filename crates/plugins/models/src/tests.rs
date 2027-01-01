//! Compares what is made of a few small models with what the script of Models 1.3.1 made of the same files: what is read of
//! them, the pictures, the faults and what a repair leaves, and the files in each format.

use crate::check::faults::{Faults, faults_of};
use crate::check::repair::repaired;
use crate::draw::camera::View;
use crate::draw::coats::{Coat, Surface};
use crate::draw::marks::Mark;
use crate::draw::textures::{Texels, Textures};
use crate::draw::{Drawing, Wish};
use crate::model::measure::Bounds;
use crate::model::normals::normals_for;
use crate::model::placed::Frame;
use crate::model::{Beyond, Model, Shade, Up};
use crate::read::{Source, read_model};
use crate::words;
use crate::write::{FORMATS, Wanted, write_model};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::picture::Pixels;
use glint_plugin::serve::Plugin;
use glint_plugin::test::{File, Window};
use glint_plugin::threads::{Home, Says, apart};
use glint_plugin::unpack::crc32;
use serde_json::{Map, Value as Json, json};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// A model in the lists: its name there, the path that it has in the tests, and the files that lie together with it.
struct Known {
    name: String,
    path: String,
    files: Vec<(String, Vec<u8>)>,
    gold: Json,
}

/// The models of the lists, with what the script made of each.
fn known() -> Vec<Known> {
    let lists: Vec<Json> = serde_json::from_str(include_str!("gold/models.json")).expect("the lists are JSON");
    let path = |own: &str| format!("D:\\{}", own.replace('/', "\\"));
    lists
        .into_iter()
        .map(|gold| {
            let own = gold["file"].as_str().expect("each has a file");
            let files = gold["files"]
                .as_object()
                .expect("each has files")
                .iter()
                .map(|(name, data)| {
                    let bytes = match data {
                        Json::String(text) => text.as_bytes().to_vec(),
                        packed => js::from_base64(packed["base64"].as_str().expect("a text")).expect("base64"),
                    };
                    (path(name), bytes)
                });
            Known {
                name: format!("{}/{own}", gold["name"].as_str().expect("each has a name")),
                path: path(own),
                files: files.collect(),
                gold,
            }
        })
        .collect()
}

impl Known {
    /// What `work` comes to on a thread of a plugin that has this model, and the window in which it was done.
    fn has<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Home, &Item) -> Done<T> + Send + Clone + 'static,
    ) -> (Done<T>, Window) {
        let end = Rc::new(RefCell::new(None));
        let ends = Rc::clone(&end);
        let plugin = Plugin::default().speaks(words::LANGUAGES).command("do", move |call| {
            let (work, ends) = (work.clone(), Rc::clone(&ends));
            async move {
                let item = call.item()?;
                let says: Says = Rc::new(|_, _| Box::pin(async { Ok(()) }));
                let done = apart(&says, move |home| work(home, &item)).await;
                *ends.borrow_mut() = Some(done);
                Ok(None)
            }
        });
        let may = json!([{ "read": "chosen" }, { "read": "beside" }, { "write": "beside" }]);
        let window = Window::open(plugin, &may, json!({}));
        for (path, bytes) in &self.files {
            let file = File::of_bytes(bytes.clone());
            window.around.files.borrow_mut().add(path, file);
        }
        window.run("do", &[&self.path]);
        let end = end.borrow_mut().take();
        (end.expect("it has ended"), window)
    }

    /// What `work` comes to with the model that is read of the file.
    fn with<T: Send + 'static>(
        &self,
        work: impl FnOnce(Model, &Home, &Item) -> Done<T> + Send + Clone + 'static,
    ) -> (Done<T>, Window) {
        self.has(|home, item| {
            let model = read_model(&Source {
                item,
                home,
                pause: &quiet,
                is_alone: false,
            })?;
            work(model, home, item)
        })
    }

    /// Whether the script read a model from the file.
    fn is_read(&self) -> bool {
        self.gold["read"].get("failed").is_none()
    }

    /// Says what is another one here than in the list, if that is so.
    #[track_caller]
    fn is(&self, what: &str, own: &Json) {
        assert_eq!(*own, self.gold[what], "{} as it is {what}", self.name);
    }
}

/// A pause in which nobody stops anything.
#[expect(clippy::unnecessary_wraps, reason = "a pause can fail")]
fn quiet(_: f64, _: f64) -> Done {
    Ok(())
}

/// The end of something that can fail, as the lists have it.
fn said(end: Done<Json>) -> Json {
    end.unwrap_or_else(|fault| json!({ "failed": fault.to_string() }))
}

fn sum(bytes: &[u8]) -> String {
    format!("{:x}", crc32(bytes))
}

/// The sum of numbers by the bytes that they have in memory, and how many they are.
fn floats(list: &[f32]) -> String {
    let bytes: Vec<u8> = list.iter().flat_map(|one| one.to_le_bytes()).collect();
    format!("{} {}", sum(&bytes), list.len())
}

fn wholes(list: &[u32]) -> String {
    let bytes: Vec<u8> = list.iter().flat_map(|one| one.to_le_bytes()).collect();
    format!("{} {}", sum(&bytes), list.len())
}

/// The sum of a JSON text with sorted names, and with each number as its bits are.
fn total(value: &Json) -> String {
    fn sorted(value: &Json) -> Json {
        match value {
            Json::Number(number) => format!("{:x}", number.as_f64().unwrap_or_default().to_bits()).into(),
            Json::Array(list) => list.iter().map(sorted).collect(),
            Json::Object(named) => {
                let mut all: Vec<_> = named
                    .iter()
                    .map(|(name, value)| (name.clone(), sorted(value)))
                    .collect();
                all.sort_by(|a, b| a.0.cmp(&b.0));
                Json::Object(all.into_iter().collect())
            }
            other => other.clone(),
        }
    }
    sum(sorted(value).to_string().as_bytes())
}

fn vector(of: [f64; 3]) -> Json {
    of.map(js::num).to_vec().into()
}

/// What a model is, with a sum in the place of each long list.
fn digest(model: &Model) -> Json {
    let beyond = |one: Beyond| match one {
        Beyond::Again => "again",
        Beyond::Mirrored => "mirrored",
        Beyond::Edge => "edge",
    };
    let materials = model.materials.iter().map(|one| {
        let picture = one.picture.as_ref().map(|picture| {
            let bytes = format!("{} {}", sum(&picture.bytes), picture.bytes.len());
            let beyond = picture.beyond.map(beyond);
            json!({ "name": picture.name, "beside": picture.beside, "bytes": bytes, "beyond": beyond })
        });
        let shade = match one.color {
            Shade::Plain => "plain",
            Shade::White => "white",
            Shade::Of(_) => "own",
        };
        json!({
            "name": one.name, "color": vector(one.color.parts()), "shade": shade, "solid": js::num(one.solid),
            "cut": one.cut.map(js::num), "isClear": one.is_clear, "rough": js::num(one.rough),
            "metal": js::num(one.metal), "isLit": one.is_lit, "picture": picture,
        })
    });
    let parts = model.parts.iter().map(|part| json!([part.name, part.from, part.to]));
    let (bounds, about) = (Bounds::of(model), &model.about);
    let corners = &model.corners;
    let [colors, normals] = [&corners.colors, &corners.normals].map(|of| of.as_ref().map(|of| wholes(of)));
    let uvs = corners.uvs.as_ref().map(|of| floats(of));
    let shape = (!model.is_cloud()).then(|| wholes(&normals_for(model).expect("there is memory")));
    json!({
        "points": floats(&model.points), "origin": vector(model.origin), "triangles": wholes(&model.triangles),
        "parts": parts.collect::<Vec<_>>(), "materials": materials.collect::<Vec<_>>(),
        "materialOf": model.material_of.as_ref().map(|of| wholes(of)), "colors": colors,
        "uvs": uvs, "normals": normals,
        "shape": shape, "low": vector(bounds.low), "high": vector(bounds.high),
        "about": {
            "unit": about.unit.map(js::num), "up": about.up.map(|up| if up == Up::Y { "y" } else { "z" }),
            "madeWith": about.made_with, "title": about.title, "author": about.author, "broken": about.broken,
            "notes": about.notes, "unread": about.unread,
        },
    })
}

#[test]
fn a_file_is_read_as_the_script_read_it() {
    for known in known() {
        let (read, _) = known.with(|model, _, _| Ok(digest(&model)));
        known.is("read", &said(read));
    }
}

/// The pixels that the lists were made with in the place of a picture, as the tests have nothing that reads one.
fn pattern(bytes: &[u8]) -> Option<Pixels> {
    let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
    if !bytes.starts_with(b"\x89PNG") || bytes.len() <= 24 {
        return None;
    }
    let (width, height) = (side(16)?, side(20)?);
    let pixel = |x: usize, y: usize| {
        let solid = if (x + y).is_multiple_of(4) { 55 } else { 255 };
        [x * 37 + y * 11, (x ^ y) * 16, y * 29, solid].map(|part| u8::try_from(part & 255).unwrap_or_default())
    };
    let data = (0..height).flat_map(|y| (0..width).flat_map(move |x| pixel(x, y)));
    Some(Pixels {
        width,
        height,
        data: data.collect::<Vec<u8>>().into(),
    })
}

/// The sums of a few pictures of a model: from several sides, in each look, and with marks.
fn pictures(model: Model) -> Done<Json> {
    let model = Arc::new(model);
    let mut own = Coat::own(&model, &Textures::default());
    for (surface, material) in own.surfaces.iter_mut().zip(&model.materials) {
        let texels = match &material.picture {
            Some(one) => pattern(&one.bytes).map(|pixels| Texels::of(pixels, one.beyond)),
            None => None,
        };
        *surface = Surface {
            texels: texels.transpose()?.map(Arc::new),
            ..surface.clone()
        };
    }
    let drawing = Drawing::of(Arc::clone(&model))?;
    let (count, points) = (model.count(), &model.points);
    let edge = |at: usize| points[((at * 7) % (points.len() / 3)) * 3 + at % 3];
    let edges: Vec<f32> = (0..count.clamp(2, 40) * 6).map(edge).collect();
    let place = |one: usize| {
        std::array::from_fn(|at| {
            if at == 3 {
                0.001
            } else {
                points[(one * 3 + at) % points.len()]
            }
        })
    };
    let blue = Mark {
        color: [0.1, 0.5, 1.0],
        edges: edges.iter().take(12).copied().collect(),
        places: Vec::new(),
    };
    let red = Mark {
        color: [0.9, 0.1, 0.2],
        edges,
        places: (0..5).map(place).collect(),
    };
    let marks = Arc::new(vec![red, blue.clone()]);
    let wish = |[turn, tilt, zoom, across, up]: [f64; 5], is_up, [width, height]: [usize; 2], coat: &Arc<Coat>| Wish {
        view: View {
            turn,
            tilt,
            zoom,
            across,
            up,
        },
        up: is_up,
        width,
        height,
        coat: Arc::clone(coat),
        is_fitted: false,
        has_edges: false,
        marks: Arc::default(),
    };
    let own = Arc::new(own);
    let corner = Wish {
        is_fitted: true,
        ..wish([-35.0, 24.0, 1.0, 0.0, 0.0], Up::Z, [96, 96], &own)
    };
    let near = Wish {
        marks: Arc::clone(&marks),
        ..wish([12.0, 80.0, 4.0, 0.2, 0.1], Up::Z, [64, 99], &own)
    };
    let shape = Wish {
        has_edges: true,
        ..wish([45.0, 45.0, 1.0, 0.0, 0.0], Up::Y, [80, 80], &Arc::new(Coat::shape()))
    };
    let back = wish([150.5, -12.0, 1.3, 0.1, -0.05], Up::Y, [121, 70], &own);
    let sketch = drawing.sketch(&wish([200.0, 10.0, 1.0, 0.0, 0.0], Up::Z, [131, 90], &own))?;
    let mut all = Map::from_iter([("sketch".into(), sum(&sketch.data).into())]);
    let mut wishes = vec![("corner", corner), ("back", back), ("near", near), ("shape", shape)];
    if count > 0 {
        let coat = Arc::new(Coat::parts(&model)?);
        let parts = Wish {
            has_edges: true,
            marks,
            ..wish([300.0, -60.0, 1.0, 0.0, 0.0], Up::Z, [77, 60], &coat)
        };
        let wrong = (0..count).map(|at| u32::from(at.is_multiple_of(5))).collect();
        let coat = Arc::new(Coat::faults(Arc::new(wrong)));
        let faults = Wish {
            marks: Arc::new(vec![blue]),
            ..wish([0.0, 0.0, 1.0, 0.0, 0.0], Up::Z, [60, 60], &coat)
        };
        wishes.extend([("parts", parts), ("faults", faults)]);
    }
    for (name, wish) in wishes {
        all.insert(name.into(), sum(&drawing.draw(&wish)?.data).into());
    }
    Ok(all.into())
}

#[test]
fn a_model_is_drawn_as_the_script_drew_it() {
    for known in known().iter().filter(|known| known.is_read()) {
        let (drawn, _) = known.with(|model, _, _| pictures(model));
        known.is("drawn", &said(drawn));
    }
}

/// What is wrong with a model, and how often each of it is there.
fn faults(model: &Model) -> (Json, Json) {
    match faults_of(model, &quiet) {
        Ok(faults) => {
            let Faults {
                counts,
                surface,
                volume,
                ..
            } = &faults;
            let counts = json!([
                counts.holes,
                counts.turned,
                counts.crowded,
                counts.doubles,
                counts.empty,
                counts.loose
            ]);
            let all = json!({
                "counts": counts, "surface": js::num(*surface), "volume": js::num(*volume),
                "isTurned": wholes(&faults.is_turned), "openEdges": floats(&faults.open_edges),
                "crowdedEdges": floats(&faults.crowded_edges), "holesAt": floats(faults.holes_at.as_flattened()),
            });
            (all, counts)
        }
        Err(fault) => {
            let failed = said(Err(fault));
            (failed.clone(), failed)
        }
    }
}

/// What is wrong with a model, and what is left of that once it is mended.
fn checked(model: &Model) -> Done<Json> {
    if model.is_cloud() {
        return Ok("cloud".into());
    }
    let (before, counts) = faults(model);
    let mended = repaired(model, &quiet)?;
    let (after, left) = faults(&mended);
    let mut is = digest(&mended);
    for name in ["materials", "about", "shape"] {
        is.as_object_mut().and_then(|is| is.remove(name));
    }
    let all = json!({ "before": before, "mended": is, "after": after });
    Ok(json!({ "before": counts, "after": left, "sum": total(&all) }))
}

#[test]
fn a_model_is_checked_and_mended_as_the_script_did_it() {
    for known in known().iter().filter(|known| known.is_read()) {
        let (checked, _) = known.with(|model, _, _| checked(&model));
        known.is("checked", &said(checked));
    }
}

/// A number in the bytes of a ZIP.
fn number(bytes: &[u8], at: usize, size: usize) -> usize {
    let own = bytes[at..at + size].iter().rev();
    own.fold(0, |sum, byte| sum * 256 + usize::from(*byte))
}

/// What a file is: its sum, and for a ZIP that of what is said of each file in it. How that is packed is another thing.
fn sum_of_file(name: &str, bytes: &[u8]) -> String {
    if name.rsplit('.').next() != Some("3mf") {
        return format!("{} {}", sum(bytes), bytes.len());
    }
    let end = bytes.len() - 22;
    let mut place = number(bytes, end + 16, 4);
    let files = (0..number(bytes, end + 10, 2)).map(|_| {
        let at = |at: usize, size: usize| number(bytes, place + at, size);
        let (name, more) = (at(28, 2), at(30, 2) + at(32, 2));
        let own = String::from_utf8_lossy(&bytes[place + 46..place + 46 + name]);
        let packed = format!("{:x} {}", at(16, 4), at(24, 4));
        let file = json!([own, packed, at(4, 2), at(6, 2), at(8, 2), at(10, 2), at(12, 4)]);
        place += 46 + name + more;
        file
    });
    total(&files.collect())
}

#[test]
fn a_model_is_written_as_the_script_wrote_it() {
    for known in known().iter().filter(|known| known.is_read()) {
        let size = known
            .files
            .iter()
            .find(|(path, _)| *path == known.path)
            .map_or(0, |(_, own)| own.len());
        let mut is = Map::new();
        for (at, format) in FORMATS.into_iter().enumerate() {
            // Each file has another of these, where it says nothing itself.
            let odd = (size + at) % 4;
            let (made, window) = known.with(move |model, home, item| {
                let from = Frame {
                    unit: model.about.unit.unwrap_or([1.0, 25.4, 10.0, 1.0][odd]),
                    up: model.about.up.unwrap_or([Up::Z, Up::Y, Up::Z, Up::Y][odd]),
                };
                let to = format.room().frame.unwrap_or(Frame {
                    unit: [1.0, 1000.0, 1.0, 25.4][odd],
                    up: [Up::Z, Up::Z, Up::Y, Up::Y][odd],
                });
                write_model(&model, &Wanted { format, from, to }, item, "new one", home, &quiet)
            });
            let files = window.around.files.borrow();
            let new = files
                .paths()
                .into_iter()
                .filter(|path| known.files.iter().all(|(own, _)| own != path));
            let sums = new.map(|path| {
                let name = path.trim_start_matches("D:\\").to_owned();
                let sum = sum_of_file(&name, &files.bytes(&path));
                (name, sum.into())
            });
            is.insert(format.kind().into(), said(made.map(|_| Json::Object(sums.collect()))));
        }
        known.is("written", &is.into());
    }
}

#[test]
fn nobody_waits_for_a_model_that_is_stopped() {
    for known in known().iter().filter(|known| known.is_read()) {
        let (read, _) = known.has(|home, item| {
            let stops = |_: f64, _: f64| Err(Fault::Stopped);
            let source = Source {
                item,
                home,
                pause: &stops,
                is_alone: false,
            };
            read_model(&source).map(|model| model.count())
        });
        // What is small is read before anybody is asked.
        if let Err(fault) = read {
            assert!(matches!(fault, Fault::Stopped), "{}: {fault}", known.name);
        }
    }
}
