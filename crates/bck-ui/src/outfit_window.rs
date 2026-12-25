//! What the player wears: a body for each clan, sex and armor. It is a face of the game's file
//! with the clans.

use bck_import::{Body, Source, Hold, arms_of, find_compiler, import_body, is_person, source_of};
use bck_project::outfits::{ARMOR, CLANS, Clan, HANDS, clans_in, plain_hands, set_body};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, SegmentedControl};

use crate::EditorState;
use crate::data_doc::DataDoc;
use crate::dialogs::Dialog;
use crate::docs::Doc;
use crate::import_dialog::{After, new_name};
use crate::look_dialog::Export;
use crate::pick_dialog::{FileKind, For, PickFile};
use crate::state::Tone;
use crate::steps::dropdown;
use crate::theme::{self, PAD, heading, hint, line, list_row, muted};

/// One body of the player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outfit {
    pub clan: String,
    pub woman: bool,
    /// The armor's protection, 0 to 5, or `HANDS`.
    pub armor: usize,
}

impl Outfit {
    /// Like `Brujah male, heavy leather`.
    pub fn words(&self) -> String {
        let part = ARMOR.get(self.armor).map_or("first-person hands".into(), |a| a.to_lowercase());
        format!("{} ({}, {part})", self.clan, if self.woman { "female" } else { "male" })
    }
}

/// What the window keeps for the file with clans.
pub struct OutfitPane {
    /// The tab's name.
    pub title: String,
    /// Show the file's entries instead, as for any other data file.
    pub as_entries: bool,
    woman: bool,
    armor: usize,
}

impl OutfitPane {
    pub fn new(path: &str) -> Option<Self> {
        path.eq_ignore_ascii_case(CLANS).then(|| Self { title: "Player outfits".into(), as_entries: false, woman: false, armor: 0 })
    }
}

impl DataDoc {
    fn clan(&self) -> Option<Clan<'_>> {
        self.outfits.as_ref()?;
        let at = self.selected.get(..2)?;
        clans_in(self.file.nodes()).find(|c| c.place == at)
    }

    /// Shows a clan in the window, or the first one.
    pub fn select_clan(&mut self, name: Option<&str>) -> bool {
        let place = clans_in(self.file.nodes()).find(|c| name.is_none_or(|n| c.name.eq_ignore_ascii_case(n))).map(|c| c.place.to_vec());
        place.map(|p| self.select(p)).is_some()
    }

    /// The outfit that is chosen, and its model.
    pub fn outfit(&self) -> Option<(Outfit, String)> {
        let (pane, clan) = (self.outfits.as_ref().filter(|p| !p.as_entries)?, self.clan()?);
        Some((Outfit { clan: clan.name.to_owned(), woman: pane.woman, armor: pane.armor }, clan.body(pane.woman, pane.armor)))
    }

    fn wear(&mut self, outfit: &Outfit, armor: &[usize], model: &str) {
        let place = self.selected.clone();
        self.edit(None, |file| set_body(file, &outfit.clan, outfit.woman, armor, model));
        self.select(place);
    }
}

fn front(s: &mut EditorState) -> Option<&mut DataDoc> {
    match s.front_doc_mut()? {
        Doc::Data(d) if d.outfits.is_some() => Some(d),
        _ => None,
    }
}

fn pane(s: &mut EditorState) -> Option<&mut OutfitPane> {
    front(s)?.outfits.as_mut()
}

impl EditorState {
    /// A file as it is laid on a body: of a whole person only the arms are for the hands.
    pub fn for_body(&self, source: Source, body: Body) -> Result<(Source, Body), String> {
        if Body::is_hands(&body.path) && is_person(&source) { arms_of(&self.vfs, &source, &body) } else { Ok((source, body)) }
    }

    /// Makes the first-person hands of a clan from the arms of one of its outfits.
    pub fn hands_from(&mut self, clan: &str, woman: bool, model: String) {
        if self.settings.mod_folder.trim().is_empty() {
            return self.tell(Tone::Bad, "Could not generate viewmodel hands", "Select a mod first (File > Select mod).");
        }
        let Some(compiler) = self.settings.game.as_deref().and_then(find_compiler) else { return self.no_compiler() };
        let (vfs, folder) = (self.vfs.clone(), self.settings.mod_folder.clone());
        let name = new_name(self, std::path::Path::new(""), "hands/");
        let name = format!("{}/{}_{}", name.rsplit_once('/').map_or("hands", |n| n.0), clan.to_ascii_lowercase(), if woman { "woman" } else { "man" });
        let after = After::Outfit(Outfit { clan: clan.to_owned(), woman, armor: HANDS });
        self.make_in_background("Generating viewmodel hands", after, move || {
            let hands = Body::read(&vfs, plain_hands(woman), None)?;
            let (source, hands) = arms_of(&vfs, &source_of(&Body::read(&vfs, &model, None)?.parcel(&vfs)), &hands)?;
            import_body(&vfs, &compiler, &source, &hands, &Hold::default(), &name, false, &folder)
        });
    }

    pub fn open_outfits(&mut self) {
        self.commit_property();
        self.open_doc(CLANS);
    }

    /// Gives the player this model for an outfit, and shows it. It counts when the file is saved.
    pub fn wear_outfit(&mut self, outfit: &Outfit, model: &str) {
        self.open_outfits();
        let Some(d) = front(self) else { return };
        d.select_clan(Some(&outfit.clan));
        if let Some(pane) = &mut d.outfits {
            (pane.as_entries, pane.woman, pane.armor) = (false, outfit.woman, outfit.armor);
        }
        d.wear(outfit, &[outfit.armor], model);
        self.refresh_preview();
    }
}

// --------------------------------------------------------------------------------- the view

/// The middle of the window: the clans, and the bodies of the chosen one.
pub fn view(doc: &DataDoc, pane: &OutfitPane, k: &'static Kit) -> El {
    let faces = SegmentedControl::new(&["Outfits", "File"], Some(usize::from(pane.as_entries)))
        .label("How the clans are shown")
        .segment_size(68.0, 24.0)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(p) = self::pane(s) {
                p.as_entries = i == 1;
            }
        })
        .build(theme::switch_kit())
        .key("outfit-faces");
    let top = row().w_full().px(PAD).py(8.0).gap(12.0).center_y();
    if pane.as_entries {
        let bar = top.child(hint(k, "Raw key-value entries for fields not shown in the outfit editor.").grow(1.0).min_w(0.0)).child(faces);
        return col().w_full().h_full().child(bar).child(line(k)).child(el().w_full().grow(1.0).min_h(0.0).child(crate::data_doc::entries_view(doc, k)));
    }
    let sex = SegmentedControl::new(&["Male", "Female"], Some(usize::from(pane.woman)))
        .label("Gender")
        .segment_size(84.0, 24.0)
        .on_pick(|s: &mut EditorState, i, _| {
            if let Some(p) = self::pane(s) {
                p.woman = i == 1;
            }
        })
        .build(theme::switch_kit())
        .key("outfit-sex");
    let chosen = doc.clan();
    let mut clans = col().w_full().padding(8.0);
    for clan in clans_in(doc.file().nodes()) {
        let own = clan.name.to_owned();
        let changed = [false, true].iter().any(|w| (0..=HANDS).any(|n| clan.differs(doc.file().saved_nodes(), *w, n)));
        clans = clans.child(
            list_row(k, chosen.is_some_and(|c| c.place == clan.place))
                .key(format!("clan-{own}"))
                .child(text(own.clone()).font(k.ty.ui_compact).color(if changed { k.c.warning.fg } else { k.c.text_base }).truncate().grow(1.0).min_w(0.0))
                .on_press(move |s: &mut EditorState| {
                    if let Some(d) = front(s) {
                        d.select_clan(Some(&own));
                    }
                }),
        );
    }
    let mut bodies = col().w_full().max_w(760.0).padding(16.0).gap(4.0);
    if let Some(clan) = chosen {
        bodies = bodies.child(hint(k, "Player models swap automatically based on equipped armor tier.").pb(8.0));
        for (n, armor) in ARMOR.iter().chain([&"First-person hands"]).enumerate() {
            if n == HANDS {
                bodies = bodies.child(el().w_full().py(8.0).child(line(k)));
            }
            let model = clan.body(pane.woman, n);
            let name = model.rsplit('/').next().unwrap_or(&model).trim_end_matches(".mdl").to_owned();
            let color = if clan.differs(doc.file().saved_nodes(), pane.woman, n) { k.c.warning.fg } else { k.c.text_muted };
            bodies = bodies.child(
                list_row(k, n == pane.armor)
                    .key(format!("outfit-{n}"))
                    .child(text(*armor).font(k.ty.ui_compact).color(k.c.text_base).w(150.0))
                    .child(text(name).font(k.ty.small).color(color).truncate().grow(1.0).min_w(0.0).help(model))
                    .child(muted(k, match n {
                        0 => "armor 0".to_owned(),
                        HANDS => "all armors".to_owned(),
                        _ => format!("armor {n}"),
                    }).color(k.c.text_faint))
                    .on_press(move |s: &mut EditorState| {
                        if let Some(p) = self::pane(s) {
                            p.armor = n;
                        }
                    }),
            );
        }
    }
    let body = row()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(col().w(220.0).h_full().child(theme::scrolling(k, "clan-list", clans)))
        .child(el().w(1.0).h_full().fill(k.c.border_weak))
        .child(col().key("outfit-side").grow(1.0).flex_basis(0.0).min_w(0.0).h_full().child(theme::scrolling(k, "outfit-bodies", bodies)));
    col().key("outfits").w_full().h_full().fill(k.c.page).child(top.child(sex).child(el().grow(1.0)).child(faces)).child(line(k)).child(body)
}

/// The panel on the right: the chosen body, and ways to change it.
pub fn side_view(doc: &DataDoc, s: &EditorState, k: &'static Kit, layer: &mut Vec<El>) -> El {
    let Some((outfit, model)) = doc.outfit() else { return hint(k, "Select a clan from the list.") };
    let small = |label: &str, help: &str| Button::new(label).variant(ButtonVariant::Neutral).control_size(ControlSize::Small).help(help);
    let (now, target) = (model.clone(), outfit.clone());
    let hands = outfit.armor == HANDS;
    let kind = if hands { FileKind::Hands } else { FileKind::Character };
    let pick = small("Choose…", if hands { "Pick a viewmodel hands mesh from the game or your mod" } else { "Pick an existing character model from the game or your mod" }).on_press(move |s: &mut EditorState, _: &mut Tx| {
        s.dialog = Some(Dialog::Pick(PickFile::new(kind, For::Outfit(target.clone()), &now)));
    });
    let mut buttons = row().w_full().gap(6.0).flex_wrap().child(pick.build(k).key("outfit-pick"));
    if Body::is_one(&model.to_ascii_lowercase()) {
        let (from, target, saved) = (model.clone(), outfit.clone(), model.clone());
        let help = if hands { "Import custom hands from Blender, or a full character model to extract its arms" } else { "Import a custom model from Blender retargeted to this skeleton" };
        let own = small("Import model…", help)
            .on_press(move |s: &mut EditorState, tx: &mut Tx| crate::body_dialog::choose_body(s, tx, from.clone(), After::Outfit(target.clone())));
        let save = small("Export for Blender…", "Export this model and its skeleton as .glb for Blender")
            .on_press(move |s: &mut EditorState, tx: &mut Tx| crate::look_dialog::choose_place(s, tx, Export::Model(saved.clone())));
        buttons = buttons.child(own.build(k).key("outfit-own-model")).child(save.build(k).key("outfit-save-model"));
    }
    let everything = {
        let (target, model) = (outfit.clone(), model.clone());
        Button::new("Apply to all armor tiers").variant(ButtonVariant::Ghost).control_size(ControlSize::Small).on_press(move |s: &mut EditorState, _: &mut Tx| {
            if let Some(d) = front(s) {
                d.wear(&target, &[0, 1, 2, 3, 4, 5], &model);
            }
        })
    };
    let name = model.rsplit('/').next().unwrap_or(&model).to_owned();
    let mut out = col()
        .child(col().w_full().child(heading(k, outfit.words())).child(muted(k, name).truncate().help(model.clone())))
        .child(crate::preview::view(s, k))
        .child(buttons);
    if hands {
        let bodies: Vec<String> = doc.clan().map(|c| (0..HANDS).map(|n| c.body(outfit.woman, n)).collect()).unwrap_or_default();
        let (clan, woman) = (outfit.clan.clone(), outfit.woman);
        let options = move || {
            // one body for many armors is there once
            let first = |(n, m): &(usize, &String)| bodies.iter().position(|b| b.eq_ignore_ascii_case(m)) == Some(*n);
            bodies.iter().enumerate().filter(first).map(|(n, m)| (m.clone(), ARMOR[n].to_owned(), String::new())).collect()
        };
        let make = dropdown(s, k, "outfit-hands-from".into(), "Generate first-person hands from an outfit's sleeves", "Generate from outfit".into(), None, options, move |s, v| s.hands_from(&clan, woman, v.to_owned()), layer);
        return out.child(row().w_full().child(make)).child(line(k)).child(hint(k, "Each clan shares one pair of viewmodel hands across all armor tiers. Updates immediately in existing saves."));
    }
    if doc.clan().is_some_and(|c| (0..HANDS).any(|n| c.body(outfit.woman, n) != model)) {
        out = out.child(row().w_full().child(everything.build(k).key("outfit-everywhere")));
    }
    out.child(line(k)).child(hint(k, "In existing saves, the new model appears as soon as the player equips or unequips armor."))
}
