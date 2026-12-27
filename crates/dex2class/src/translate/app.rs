//! The dex files of one app, translated together. A multidex app calls across its dex
//! files, so classes are looked up across all of them, and the constructors the
//! translator adds to classes (`codegen::synthetic_inits`) are planned for the whole app
//! before any class translates: a call in one dex may need a constructor on a class of
//! another.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::ClassInfo;
use super::codegen::{self, SyntheticInit};
use super::enums;
use super::meta;
use crate::dex::{ClassDef, Dex};

/// All dex files of an app, with app-wide class ids: class def `i` of dex `d` is class
/// `base[d] + i`. Build it once and share it across threads.
pub struct App<'a> {
    pub(crate) dexes: &'a [Dex],
    /// Facts about classes no dex of the app defines.
    pub(crate) info: &'a dyn ClassInfo,
    base: Vec<u32>,
    /// Per dex: the class of each type (by type index) a dex of the app defines, else
    /// `u32::MAX`. A type defined twice is the first dex's, as on ART.
    classes: Vec<Vec<u32>>,
    /// `(enclosing class, nested class)` where the two are in different dexes, sorted.
    nested: Vec<(u32, u32)>,
    /// Constructors to add, sorted by class.
    inits: Vec<SyntheticInit>,
    /// [`enums::constant_names`] of the enums annotations have named so far, by class.
    enum_names: Mutex<HashMap<u32, Arc<HashMap<String, String>>>>,
}

impl<'a> App<'a> {
    pub fn new(dexes: &'a [Dex], info: &'a dyn ClassInfo) -> Self {
        let mut base = Vec::with_capacity(dexes.len());
        let mut by_desc: HashMap<&[u8], u32> = HashMap::new();
        let mut n = 0u32;
        for dex in dexes {
            base.push(n);
            for def in &dex.classes {
                by_desc.entry(type_bytes(dex, def.ty)).or_insert(n);
                n += 1;
            }
        }
        let classes = dexes
            .iter()
            .map(|dex| {
                (0..dex.types.len() as u32)
                    .map(|t| by_desc.get(type_bytes(dex, t)).copied().unwrap_or(u32::MAX))
                    .collect()
            })
            .collect();
        let mut app = App {
            dexes,
            info,
            base,
            classes,
            nested: Vec::new(),
            inits: Vec::new(),
            enum_names: Mutex::default(),
        };
        app.nested = app.nested_across_dexes();
        app.inits = codegen::synthetic_inits(&app);
        app
    }

    fn nested_across_dexes(&self) -> Vec<(u32, u32)> {
        let mut nested = Vec::new();
        for (d, dex) in self.dexes.iter().enumerate() {
            for (i, def) in dex.classes.iter().enumerate() {
                let outer = meta::enclosing_type(dex, def).and_then(|ty| self.class_of(d, ty));
                if let Some(outer) = outer.filter(|&o| self.def(o).0 != d) {
                    nested.push((outer, self.class_at(d, i)));
                }
            }
        }
        nested.sort_unstable();
        nested
    }

    /// The dex index and class def of each class nested in `class` that another dex defines.
    pub(crate) fn nested_elsewhere(
        &self,
        class: u32,
    ) -> impl Iterator<Item = (usize, &'a ClassDef)> + '_ {
        let start = self.nested.partition_point(|&(outer, _)| outer < class);
        self.nested[start..]
            .iter()
            .take_while(move |&&(outer, _)| outer == class)
            .map(|&(_, inner)| self.def(inner))
    }

    /// The class of type `ty` of dex `dex`, if a dex of the app defines it.
    pub(crate) fn class_of(&self, dex: usize, ty: u32) -> Option<u32> {
        let c = *self.classes.get(dex)?.get(ty as usize)?;
        (c != u32::MAX).then_some(c)
    }

    /// The class of class def `def` of dex `dex`.
    pub(crate) fn class_at(&self, dex: usize, def: usize) -> u32 {
        self.base[dex] + def as u32
    }

    /// The dex index and class def of `class`.
    pub(crate) fn def(&self, class: u32) -> (usize, &'a ClassDef) {
        let d = self.base.partition_point(|&b| b <= class) - 1;
        (d, &self.dexes[d].classes[(class - self.base[d]) as usize])
    }

    /// The direct superclass of `class` if a dex of the app defines it.
    pub(crate) fn superclass(&self, class: u32) -> Option<u32> {
        let (d, def) = self.def(class);
        self.class_of(d, def.superclass?)
    }

    /// The `name()` of the constant in static field `field` of enum `class`: what a JVM
    /// annotation names it by.
    pub(crate) fn enum_constant_name(&self, class: u32, field: &str) -> Option<String> {
        let names = {
            let mut cache = self.enum_names.lock().unwrap_or_else(|e| e.into_inner());
            cache
                .entry(class)
                .or_insert_with(|| {
                    let (d, def) = self.def(class);
                    Arc::new(enums::constant_names(&self.dexes[d], def))
                })
                .clone()
        };
        names.get(field).cloned()
    }

    /// Constructors to add to `class`.
    pub(crate) fn inits_of(&self, class: u32) -> &[SyntheticInit] {
        let start = self.inits.partition_point(|s| s.class < class);
        let end = self.inits.partition_point(|s| s.class <= class);
        &self.inits[start..end]
    }
}

/// The descriptor of type `ty` of `dex`, as bytes.
pub(crate) fn type_bytes(dex: &Dex, ty: u32) -> &[u8] {
    &dex.strings[dex.types[ty as usize] as usize]
}
