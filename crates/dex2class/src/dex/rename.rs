//! Classes an app links against that the host JVM can't supply under their own name: Android
//! libcore's `sun.misc.BASE64Encoder`/`BASE64Decoder` live in a package the JDK's
//! `jdk.unsupported` module owns, so no class path can add them. References to them name the
//! framework's copies in `droiduin.runtime` instead. And an app's own classes in a `java.*`
//! package Android doesn't have (Discord's `java.com.reactnativekeyboardcontroller`, a source
//! folder taken for a package): ART loads them, the JVM lets only its own loaders define
//! `java/` classes, so they move to `java_/`. `dalvik.system.BaseDexClassLoader` looks them up
//! there; their `Class.getName()` shows it.
//!
//! [`Dex::type_desc`](super::Dex::type_desc) applies the rename, so it reaches every name the
//! translator emits (class, member and descriptor references, declarations) or looks up on
//! the host; a type's identity (its string in the dex) is unchanged.

/// Renamed class descriptors and their replacements.
const RENAMES: &[(&str, &str)] = &[
    (
        "Lsun/misc/BASE64Decoder;",
        "Ldroiduin/runtime/BASE64Decoder;",
    ),
    (
        "Lsun/misc/BASE64Encoder;",
        "Ldroiduin/runtime/BASE64Encoder;",
    ),
];

/// The packages under `java` of Android and the JDK.
const JAVA_PACKAGES: &[&str] = &[
    "applet", "awt", "beans", "io", "lang", "math", "net", "nio", "rmi", "security", "sql", "text",
    "time", "util",
];

/// Type descriptor `desc`, or an array of it, with a renamed class replaced; `None` when it
/// names none.
pub(super) fn rename(desc: &str) -> Option<String> {
    let elem = desc.trim_start_matches('[');
    let dims = &desc[..desc.len() - elem.len()];
    if let Some(rest) = elem.strip_prefix("Ljava/") {
        let own = match rest.split_once('/') {
            Some((package, _)) => !JAVA_PACKAGES.contains(&package),
            None => false,
        };
        return own.then(|| [dims, "Ljava_/", rest].concat());
    }
    if !elem.starts_with("Lsun/misc/") {
        return None;
    }
    let (_, to) = RENAMES.iter().find(|(from, _)| *from == elem)?;
    Some([dims, to].concat())
}

/// The internal name (`a/b/C`) class `name` is translated to, if renamed: what a lookup by the
/// app's own name for it must ask for.
pub fn renamed_class(name: &str) -> Option<String> {
    let desc = rename(&format!("L{name};"))?;
    Some(desc[1..desc.len() - 1].to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renames_by_internal_name() {
        assert_eq!(
            renamed_class("java/com/example/Spec").as_deref(),
            Some("java_/com/example/Spec")
        );
        assert_eq!(renamed_class("java/util/Map$Entry"), None);
    }

    #[test]
    fn renames_classes_and_their_arrays_only() {
        assert_eq!(
            rename("Lsun/misc/BASE64Encoder;").as_deref(),
            Some("Ldroiduin/runtime/BASE64Encoder;")
        );
        assert_eq!(
            rename("[[Lsun/misc/BASE64Decoder;").as_deref(),
            Some("[[Ldroiduin/runtime/BASE64Decoder;")
        );
        assert_eq!(
            rename("[Ljava/com/example/Spec;").as_deref(),
            Some("[Ljava_/com/example/Spec;")
        );
        for kept in [
            "Ljava/util/List;",
            "Ljavax/inject/Inject;",
            "Lsun/misc/Unsafe;",
            "Ljava/lang/String;",
            "[I",
            "I",
        ] {
            assert_eq!(rename(kept), None, "{kept}");
        }
    }
}
