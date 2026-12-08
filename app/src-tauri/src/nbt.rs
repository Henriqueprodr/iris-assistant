//! Minecraft NBT (named binary tags), as Hypixel sends inventories: base64 of gzip of NBT.
//! `decode` turns a blob into JSON; `items` boils that down to what a person cares about
//! (name, count, SkyBlock id, reforge, enchantments, the first lore lines).

use serde_json::{json, Map, Value};
use std::io::Read;

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self.b.get(self.i..self.i + n).ok_or("NBT ends too early")?;
        self.i += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(i16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn string(&mut self) -> Result<String, String> {
        let n = u16::from_be_bytes(self.take(2)?.try_into().unwrap()) as usize;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    fn len(&mut self) -> Result<usize, String> {
        let n = self.i32()?;
        if n < 0 || n as usize > self.b.len() {
            return Err("NBT has a bad length".into());
        }
        Ok(n as usize)
    }

    fn value(&mut self, tag: u8, depth: u32) -> Result<Value, String> {
        if depth > 64 {
            return Err("NBT is nested too deep".into());
        }
        Ok(match tag {
            1 => json!(self.u8()? as i8),
            2 => json!(self.i16()?),
            3 => json!(self.i32()?),
            4 => json!(self.i64()?),
            5 => json!(f32::from_be_bytes(self.take(4)?.try_into().unwrap())),
            6 => json!(f64::from_be_bytes(self.take(8)?.try_into().unwrap())),
            7 => {
                let n = self.len()?;
                self.take(n)?;
                json!(format!("<{n} bytes>"))
            }
            8 => json!(self.string()?),
            9 => {
                let t = self.u8()?;
                let n = self.len()?;
                let mut v = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    v.push(self.value(t, depth + 1)?);
                }
                Value::Array(v)
            }
            10 => {
                let mut m = Map::new();
                loop {
                    let t = self.u8()?;
                    if t == 0 {
                        break;
                    }
                    let k = self.string()?;
                    m.insert(k, self.value(t, depth + 1)?);
                }
                Value::Object(m)
            }
            11 => {
                let n = self.len()?;
                Value::Array((0..n).map(|_| self.i32().map(|x| json!(x))).collect::<Result<_, _>>()?)
            }
            12 => {
                let n = self.len()?;
                self.take(n * 8)?;
                json!(format!("<{n} longs>"))
            }
            t => return Err(format!("unknown NBT tag {t}")),
        })
    }
}

/// base64(gzip(NBT)) → JSON.
pub fn decode(b64: &str) -> Result<Value, String> {
    use base64::Engine;
    let gz = base64::engine::general_purpose::STANDARD.decode(b64.trim()).map_err(|e| format!("not base64: {e}"))?;
    let mut raw = Vec::new();
    flate2::read::GzDecoder::new(&gz[..]).take(64 * 1024 * 1024).read_to_end(&mut raw).map_err(|e| format!("not gzip: {e}"))?;
    let mut r = Reader { b: &raw, i: 0 };
    let tag = r.u8()?;
    if tag == 0 {
        return Ok(Value::Null);
    }
    let _name = r.string()?;
    r.value(tag, 0)
}

/// Removes Minecraft's § colour and style codes.
pub fn plain(s: &str) -> String {
    let mut out = String::new();
    let mut skip = false;
    for c in s.chars() {
        if skip {
            skip = false;
            continue;
        }
        if c == '§' {
            skip = true;
            continue;
        }
        out.push(c);
    }
    out.trim().to_string()
}

/// A text value that may be a plain string or a JSON/NBT text component.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) if s.starts_with('{') => serde_json::from_str::<Value>(s).map(|j| text_of(&j)).unwrap_or_else(|_| plain(s)),
        Value::String(s) => plain(s),
        Value::Object(o) => {
            let mut t = o.get("text").map(text_of).unwrap_or_default();
            for e in o.get("extra").and_then(Value::as_array).into_iter().flatten() {
                t.push_str(&text_of(e));
            }
            t
        }
        _ => String::new(),
    }
}

/// The items in a decoded inventory: one JSON object per filled slot.
pub fn items(v: &Value) -> Vec<Value> {
    let list = v.get("i").and_then(Value::as_array).cloned().or_else(|| v.as_array().cloned()).unwrap_or_default();
    let mut out = Vec::new();
    for (slot, it) in list.iter().enumerate() {
        let Some(o) = it.as_object() else { continue };
        if o.is_empty() {
            continue;
        }
        let tag = &it["tag"];
        let comps = &it["components"];
        let name = tag["display"]["Name"]
            .as_str()
            .map(plain)
            .filter(|s| !s.is_empty())
            .or_else(|| Some(text_of(&comps["minecraft:custom_name"])).filter(|s| !s.is_empty()))
            .unwrap_or_default();
        let lore: Vec<String> = tag["display"]["Lore"]
            .as_array()
            .or_else(|| comps["minecraft:lore"].as_array())
            .map(|a| a.iter().map(text_of).filter(|l| !l.is_empty()).collect())
            .unwrap_or_default();
        let extra = if tag["ExtraAttributes"].is_object() { &tag["ExtraAttributes"] } else { &comps["minecraft:custom_data"] };
        let mut item = Map::new();
        item.insert("slot".into(), json!(slot));
        item.insert("name".into(), json!(name));
        let count = it.get("Count").or_else(|| it.get("count")).and_then(Value::as_i64).unwrap_or(1);
        if count != 1 {
            item.insert("count".into(), json!(count));
        }
        if let Some(id) = extra["id"].as_str() {
            item.insert("id".into(), json!(id));
        }
        if let Some(r) = extra["modifier"].as_str() {
            item.insert("reforge".into(), json!(r));
        }
        if let Some(e) = extra["enchantments"].as_object().filter(|e| !e.is_empty()) {
            item.insert("enchants".into(), Value::Object(e.clone()));
        }
        for k in ["hot_potato_count", "rarity_upgrades", "stars", "upgrade_level", "dungeon_item_level", "petInfo"] {
            if let Some(x) = extra.get(k) {
                item.insert(k.into(), x.clone());
            }
        }
        // the rarity line is the last one; the stats are at the top
        if let Some(r) = lore.last() {
            item.insert("rarity".into(), json!(r));
        }
        let top: Vec<&String> = lore.iter().take(8).collect();
        if !top.is_empty() {
            item.insert("lore".into(), json!(top));
        }
        out.push(Value::Object(item));
    }
    out
}

/// Replaces every inventory blob (`{"data": "H4sI…"}`) inside `v` with its items.
pub fn expand_blobs(v: &mut Value) {
    match v {
        Value::Object(m) => {
            if let Some(Value::String(d)) = m.get("data") {
                if d.starts_with("H4sI") {
                    if let Ok(dec) = decode(d) {
                        *v = json!({"items": items(&dec)});
                        return;
                    }
                }
            }
            for x in m.values_mut() {
                expand_blobs(x);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(expand_blobs),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes NBT the way the game does, for building test blobs.
    #[derive(Default)]
    struct W(Vec<u8>);
    impl W {
        fn name(&mut self, tag: u8, name: &str) -> &mut Self {
            self.0.push(tag);
            self.str(name)
        }
        fn str(&mut self, s: &str) -> &mut Self {
            self.0.extend((s.len() as u16).to_be_bytes());
            self.0.extend(s.as_bytes());
            self
        }
        fn end(&mut self) -> &mut Self {
            self.0.push(0);
            self
        }
    }

    /// An inventory with one pair of boots, as base64(gzip(NBT)).
    fn boots_blob() -> String {
        use base64::Engine;
        use std::io::Write;
        let mut w = W::default();
        w.name(10, "").name(9, "i");
        w.0.push(10);
        w.0.extend(1i32.to_be_bytes());
        w.name(1, "Count").0.push(1);
        w.name(10, "tag").name(10, "display").name(8, "Name").str("§aMythic Backwater Boots");
        w.name(9, "Lore").0.push(8);
        w.0.extend(2i32.to_be_bytes());
        w.str("§7Defense: §a+40").str("§a§lUNCOMMON BOOTS").end();
        w.name(10, "ExtraAttributes").name(8, "id").str("BACKWATER_BOOTS").name(8, "modifier").str("mythic");
        w.name(10, "enchantments").name(3, "growth").0.extend(5i32.to_be_bytes());
        w.end().end().end().end().end();
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&w.0).unwrap();
        base64::engine::general_purpose::STANDARD.encode(gz.finish().unwrap())
    }

    #[test]
    fn decodes_an_armor_blob() {
        let blob = boots_blob();
        let v = decode(&blob).unwrap();
        let it = items(&v);
        assert!(!it.is_empty());
        let boots = &it[0];
        assert_eq!(boots["name"], "Mythic Backwater Boots");
        assert_eq!(boots["id"], "BACKWATER_BOOTS");
        assert_eq!(boots["reforge"], "mythic");
        assert_eq!(boots["enchants"]["growth"], 5);
        assert_eq!(boots["rarity"], "UNCOMMON BOOTS");
        let mut wrapped = json!({"inv_armor": {"type": 0, "data": blob}});
        expand_blobs(&mut wrapped);
        assert_eq!(wrapped["inv_armor"]["items"][0]["name"], "Mythic Backwater Boots");
    }

    #[test]
    fn strips_colour_codes() {
        assert_eq!(plain("§a§lUNCOMMON BOOTS"), "UNCOMMON BOOTS");
    }
}
