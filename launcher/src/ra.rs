//! RetroAchievements: signing in for a token (the password goes to the site
//! once and is never kept) and the game's list with this player's unlocks,
//! saved in launcher_cache for when the site is out of reach. Same requests,
//! cache files and filters as the old launchers' ra.cpp.

use crate::update::{self, Net};
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::Path;

const DOREQUEST: &str = "https://retroachievements.org/dorequest.php";
const MEDIA: &str = "https://media.retroachievements.org/Badge/";
const LIMIT: u64 = 8 << 20;

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    Net(Net),
    /// The site's own words (wrong password, expired token).
    Site(String),
    /// An answer that is not the site's JSON.
    Unreadable,
}

#[derive(Clone, Debug, Default)]
pub struct Login {
    pub user: String,
    pub token: String,
    pub score: i64,
    pub softcore_score: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    Missable,
    Story,
    Ending,
}

#[derive(Clone, Debug)]
pub struct Achievement {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub badge: String,
    pub kind: Kind,
    pub points: i64,
    pub unlocked: bool,
    pub hardcore: bool,
}

impl Achievement {
    /// The picture as it is now: in color once unlocked.
    pub fn badge_file(&self) -> String {
        if self.unlocked { format!("{}.png", self.badge) } else { format!("{}_lock.png", self.badge) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Set {
    pub title: String,
    pub list: Vec<Achievement>,
    /// The site was out of reach: the list saved last time, and why.
    pub offline: Option<Error>,
}

impl Set {
    pub fn unlocked(&self) -> usize {
        self.list.iter().filter(|a| a.unlocked).count()
    }
    pub fn points(&self) -> (i64, i64) {
        (self.list.iter().filter(|a| a.unlocked).map(|a| a.points).sum(), self.list.iter().map(|a| a.points).sum())
    }
}

pub fn game_page(game_id: u32) -> String {
    format!("https://retroachievements.org/game/{game_id}")
}

pub fn achievement_page(id: u32) -> String {
    format!("https://retroachievements.org/achievement/{id}")
}

pub const CREATE_ACCOUNT: &str = "https://retroachievements.org/createaccount.php";

fn post(agent_name: &str, form: &[(&str, &str)]) -> Result<Value, Error> {
    let agent = update::agent(DOREQUEST, agent_name, false).map_err(Error::Net)?;
    let (_, bytes) = update::body(agent.post(DOREQUEST).send_form(form.iter().copied()), LIMIT).map_err(Error::Net)?;
    let json: Value = serde_json::from_slice(&bytes).map_err(|_| Error::Unreadable)?;
    if json["Success"].as_bool() == Some(true) {
        return Ok(json);
    }
    Err(json["Error"].as_str().filter(|e| !e.is_empty()).map_or(Error::Unreadable, |e| Error::Site(e.to_owned())))
}

pub fn login(agent_name: &str, user: &str, password: &str) -> Result<Login, Error> {
    let j = post(agent_name, &[("r", "login2"), ("u", user), ("p", password)])?;
    let token = j["Token"].as_str().unwrap_or_default().to_owned();
    if token.is_empty() {
        return Err(Error::Unreadable);
    }
    Ok(Login {
        user: j["User"].as_str().filter(|u| !u.is_empty()).unwrap_or(user).to_owned(),
        token,
        score: j["Score"].as_i64().unwrap_or(0),
        softcore_score: j["SoftcoreScore"].as_i64().unwrap_or(0),
    })
}

fn parse_set(j: &Value) -> Set {
    let mut set = Set { title: j["Title"].as_str().unwrap_or_default().to_owned(), ..Default::default() };
    for s in j["Sets"].as_array().into_iter().flatten() {
        for a in s["Achievements"].as_array().into_iter().flatten() {
            let id = a["ID"].as_u64().unwrap_or(0) as u32;
            // 3 = the official set; 5 = unofficial; ids past 100000000 are the
            // server's own warnings ("Unknown Emulator"), not achievements
            if a["Flags"].as_i64() != Some(3) || id >= 100_000_000 {
                continue;
            }
            let s = |k: &str| a[k].as_str().unwrap_or_default().to_owned();
            set.list.push(Achievement {
                id,
                title: s("Title"),
                description: s("Description"),
                badge: s("BadgeName"),
                kind: match a["Type"].as_str() {
                    Some("missable") => Kind::Missable,
                    Some("progression") => Kind::Story,
                    Some("win_condition") => Kind::Ending,
                    _ => Kind::Plain,
                },
                points: a["Points"].as_i64().unwrap_or(0),
                unlocked: false,
                hardcore: false,
            });
        }
    }
    set
}

fn unlock_ids(j: &Value) -> HashSet<u32> {
    j["UserUnlocks"].as_array().into_iter().flatten().filter_map(|v| v.as_u64()).map(|v| v as u32).collect()
}

/// The list and this player's unlocks; the site out of reach gives the cached
/// copy (`offline` says why), and no copy gives the error.
pub fn fetch(agent_name: &str, game_id: u32, user: &str, token: &str, cache: &Path) -> Result<Set, Error> {
    let set_file = cache.join(format!("ra_set_{game_id}.json"));
    let unl_file = cache.join(format!("ra_unlocks_{game_id}.txt"));
    let g = game_id.to_string();
    let auth = [("u", user), ("t", token), ("g", g.as_str())];
    let ask = |r: &str, extra: &[(&'static str, &'static str)]| {
        let form: Vec<(&str, &str)> = [("r", r)].into_iter().chain(auth).chain(extra.iter().copied()).collect();
        post(agent_name, &form)
    };
    let (mut set, fresh) = match ask("achievementsets", &[]) {
        Ok(j) => {
            let _ = fs::create_dir_all(cache);
            let _ = crate::files::write_file(&set_file, j.to_string().as_bytes());
            (parse_set(&j), true)
        }
        Err(why) => {
            let cached: Value = fs::read(&set_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or_else(|| why.clone())?;
            (Set { offline: Some(why), ..parse_set(&cached) }, false)
        }
    };
    // None: the list is the saved one, and so are the unlocks
    let unlocks = fresh.then(|| -> Result<_, Error> { Ok((unlock_ids(&ask("unlocks", &[("h", "0")])?), unlock_ids(&ask("unlocks", &[("h", "1")])?))) });
    let (soft, hard) = match unlocks {
        Some(Ok((soft, hard))) => {
            // "h <id>" lines are Hardcore unlocks, plain ids normal ones
            let mut text: String = soft.iter().map(|id| format!("{id}\n")).collect();
            text.extend(hard.iter().map(|id| format!("h{id}\n")));
            let _ = crate::files::write_file(&unl_file, text.as_bytes());
            (soft, hard)
        }
        failed => {
            // a new list with the saved unlocks says so, as a saved list does
            if let Some(Err(why)) = failed {
                set.offline = Some(why);
            }
            read_unlocks(&fs::read_to_string(&unl_file).unwrap_or_default())
        }
    };
    for a in &mut set.list {
        a.hardcore = hard.contains(&a.id);
        a.unlocked = a.hardcore || soft.contains(&a.id);
    }
    Ok(set)
}

fn read_unlocks(text: &str) -> (HashSet<u32>, HashSet<u32>) {
    let (mut soft, mut hard) = (HashSet::new(), HashSet::new());
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match line.strip_prefix('h') {
            Some(id) => hard.extend(id.parse::<u32>().ok()),
            None => soft.extend(line.parse::<u32>().ok()),
        }
    }
    (soft, hard)
}

/// A badge picture, from launcher_cache\badges or the site (then kept there).
pub fn badge(agent_name: &str, file: &str, cache: &Path) -> Option<Vec<u8>> {
    // the name goes into a path: digits, "_lock" and ".png" only
    if file.is_empty() || !file.trim_end_matches(".png").trim_end_matches("_lock").bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let path = cache.join("badges").join(file);
    if let Some(bytes) = fs::read(&path).ok().filter(|b| !b.is_empty()) {
        return Some(bytes);
    }
    let url = format!("{MEDIA}{file}");
    let agent = update::agent(&url, agent_name, true).ok()?;
    let (_, bytes) = update::body(agent.get(&url).call(), LIMIT).ok()?;
    let _ = fs::create_dir_all(path.parent()?);
    let _ = crate::files::write_file(&path, &bytes);
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_set_keeps_the_official_achievements_and_the_unlocks_come_back_from_the_cache() {
        let j: Value = serde_json::from_str(
            r#"{"Success":true,"Title":"T","Sets":[{"Achievements":[
                {"ID":1,"Flags":3,"Title":"A","Points":5,"Type":"missable","BadgeName":"123"},
                {"ID":2,"Flags":5,"Title":"unofficial"},
                {"ID":100000001,"Flags":3,"Title":"warning"},
                {"ID":3,"Flags":3,"Title":"C","Points":10,"Type":"win_condition","BadgeName":"7"}]}]}"#,
        )
        .unwrap();
        let mut set = parse_set(&j);
        assert_eq!(set.list.iter().map(|a| a.id).collect::<Vec<_>>(), [1, 3]);
        assert_eq!((set.list[0].kind, set.list[1].kind), (Kind::Missable, Kind::Ending));
        let (soft, hard) = read_unlocks("1\nh3\n\nx\n");
        for a in &mut set.list {
            a.hardcore = hard.contains(&a.id);
            a.unlocked = a.hardcore || soft.contains(&a.id);
        }
        assert_eq!((set.unlocked(), set.points()), (2, (15, 15)));
        assert!(set.list[1].hardcore && !set.list[0].hardcore);
        assert_eq!(set.list[0].badge_file(), "123.png");
    }

    #[test]
    fn a_badge_name_never_leaves_the_folder() {
        let d = std::env::temp_dir().join("psx-launcher-ra-badge");
        for bad in ["", "..\\x.png", "12/3.png", "abc.png"] {
            assert!(badge("t", bad, &d).is_none(), "{bad}");
        }
    }
}
