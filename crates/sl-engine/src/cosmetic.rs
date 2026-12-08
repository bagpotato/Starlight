//! Cosmetic ad-block filtering shared by both engines: the page's hide selectors
//! (from the filter lists, never from the page) injected as one `<style>`.

/// The cosmetic-filter script: inserts one `<style>` (once per document). `css` is
/// embedded as a JSON string, so no character of it can end the literal or the script.
pub fn cosmetic_script(css: &str) -> String {
    let lit = serde_json::to_string(css).unwrap_or_else(|_| "\"\"".to_owned());
    format!(
        "(()=>{{try{{const d=document;if(d.querySelector('style[data-sl-cosmetic]'))return;\
const s=d.createElement('style');s.setAttribute('data-sl-cosmetic','');s.textContent={lit};\
(d.head||d.documentElement).appendChild(s);}}catch(_){{}}}})();"
    )
}
