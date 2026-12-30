use std::collections::{BTreeSet, HashMap};

use crate::geom::V2;
use crate::kiid::Kiid;

use super::board::Board;
use super::drc::describe::track_length;
use super::line_shape::{Corners, Ends, Leg, Line, Outline, Taper, curved, outline};
use super::setup::StackupItemType;
use super::track::{BoardTrack, Track};

pub const RADIUS_IN_WIDTHS: i32 = 3;

#[derive(Debug, Clone, PartialEq)]
pub enum TraceError {
    NoTracks,
    Branches(V2),
    Loop,
    Widths(i32, i32),
    NoHeight,
    Plain,
    TaperTooLong { length: i32, trace: f64 },
    CutsOff(V2),
}

impl std::fmt::Display for TraceError {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mm = |value: i32| f64::from(value) / 1e6;
        match self {
            TraceError::NoTracks => write!(out, "select one or more tracks"),
            TraceError::Branches(at) => write!(out, "the tracks branch at {}, {} mm: select the tracks of one path", mm(at.x), mm(at.y)),
            TraceError::Loop => write!(out, "the tracks form a closed loop, which has no ends"),
            TraceError::Widths(one, other) => write!(out, "the tracks have different widths ({} and {} mm): select tracks of one width", mm(*one), mm(*other)),
            TraceError::NoHeight => write!(out, "the board has no layer stack to take the dielectric height from: set the layer stack in Board Setup, or give the height"),
            TraceError::Plain => write!(out, "round ends, round corners and one width are what a track has already"),
            TraceError::TaperTooLong { length, trace } => write!(out, "the taper of {} mm is longer than the trace of {:.3} mm", mm(*length), trace / 1e6),
            TraceError::CutsOff(at) => write!(out, "a curve of this radius would miss the via, pad or track that joins the trace at {}, {} mm: choose a smaller radius", mm(at.x), mm(at.y)),
        }
    }
}

impl std::error::Error for TraceError {}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CornerChoice {
    Round,
    Square,
    Miter(f64),
    Adaptive { height: Option<i32> },
    Curve { radius: Option<i32> },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub ids: Vec<Kiid>,
    pub whole: bool,
    pub ends: Ends,
    pub corners: CornerChoice,
    pub taper: Option<Taper>,
    pub from_other_end: bool,
}

pub enum Made {
    Copper(Outline),
    Tracks(Vec<Leg>),
}

pub struct Shaped {
    pub pattern: Track,
    pub tracks: Vec<Kiid>,
    pub length: f64,
    pub made: Made,
    pub limited: usize,
    pub cuts: Vec<f64>,
}

type Place = (i32, i32, i32);

fn ends_of(track: &Track) -> [V2; 2] {
    [track.start, track.end]
}

fn place(track: &Track, at: V2) -> Place {
    (track.layer.0 as i32, at.x, at.y)
}

fn meetings<'a>(tracks: impl Iterator<Item = (usize, &'a Track)>) -> HashMap<Place, Vec<usize>> {
    let mut found: HashMap<Place, Vec<usize>> = HashMap::new();
    for (index, track) in tracks {
        for at in ends_of(track) {
            found.entry(place(track, at)).or_default().push(index);
        }
    }
    found
}

fn track_at(board: &Board, index: usize) -> Option<&Track> {
    match &board.tracks[index] {
        BoardTrack::Track(track) => Some(track),
        BoardTrack::Via(_) => None,
    }
}

fn stops_at(board: &Board, track: &Track, at: V2) -> bool {
    let via = board.tracks.iter().any(|item| matches!(item, BoardTrack::Via(via) if via.is_on_layer(track.layer, board) && via.hit_test(at, 0)));
    via || board.footprints.iter().flat_map(|footprint| &footprint.pads).any(|pad| pad.hit_test_on_layer(at, 0, track.layer, board.design.max_error))
}

fn every_track(board: &Board) -> impl Iterator<Item = (usize, &Track)> {
    (0..board.tracks.len()).filter_map(|index| track_at(board, index).map(|track| (index, track))).filter(|(_, track)| track.start != track.end)
}

pub fn chosen_tracks(board: &Board, ids: &[Kiid], whole: bool) -> BTreeSet<usize> {
    let mut chosen: BTreeSet<usize> = every_track(board).filter(|(_, track)| ids.contains(&track.uuid)).map(|(index, _)| index).collect();
    if !whole {
        return chosen;
    }
    let meeting = meetings(every_track(board));
    let mut open: Vec<usize> = chosen.iter().copied().collect();
    while let Some(index) = open.pop() {
        let Some(track) = track_at(board, index) else { continue };
        for at in ends_of(track) {
            let [one, other] = meeting[&place(track, at)][..] else { continue };
            let next = if one == index { other } else { one };
            let fits = track_at(board, next).is_some_and(|next| next.net == track.net && next.width == track.width);
            if fits && !chosen.contains(&next) && !stops_at(board, track, at) {
                chosen.insert(next);
                open.push(next);
            }
        }
    }
    chosen
}

struct Trace {
    tracks: Vec<usize>,
    path: Vec<Leg>,
}

fn traces(board: &Board, chosen: &BTreeSet<usize>) -> Result<Vec<Trace>, TraceError> {
    let chosen_track = |index: usize| track_at(board, index).expect("only tracks are chosen");
    let every = meetings(every_track(board));
    let mut meeting = meetings(chosen.iter().map(|&index| (index, chosen_track(index))));
    meeting.retain(|at, tracks| tracks.len() > 1 && tracks.len() == every[at].len() && !stops_at(board, chosen_track(tracks[0]), V2::new(at.1, at.2)));
    if let Some((&(_, x, y), _)) = meeting.iter().filter(|(_, tracks)| tracks.len() > 2).min_by_key(|(at, _)| **at) {
        return Err(TraceError::Branches(V2::new(x, y)));
    }
    let next_at = |index: usize, at: V2| meeting.get(&place(chosen_track(index), at)).and_then(|tracks| tracks.iter().copied().find(|&next| next != index));
    let (mut left, mut found) = (chosen.clone(), Vec::new());
    while let Some(&some) = left.first() {
        let begins = |index: usize| ends_of(chosen_track(index)).into_iter().find(|&at| next_at(index, at).is_none()).map(|at| (index, at));
        let mut reached = BTreeSet::from([some]);
        let mut open = vec![some];
        while let Some(index) = open.pop() {
            for at in ends_of(chosen_track(index)) {
                open.extend(next_at(index, at).filter(|&next| reached.insert(next)));
            }
        }
        let (mut index, mut at) = reached.iter().find_map(|&index| begins(index)).ok_or(TraceError::Loop)?;
        let mut trace = Trace { tracks: Vec::new(), path: Vec::new() };
        loop {
            left.remove(&index);
            let track = chosen_track(index);
            let end = if track.start == at { track.end } else { track.start };
            trace.tracks.push(index);
            trace.path.push(Leg { start: at, mid: track.mid, end });
            match next_at(index, end) {
                Some(next) => (index, at) = (next, end),
                None => break,
            }
        }
        found.push(trace);
    }
    Ok(found)
}

pub fn dielectric_height(board: &Board, track: &Track) -> Option<i32> {
    if !board.design.has_stackup {
        return None;
    }
    let (mut height, mut before, mut after, mut passed) = (0, None, None, false);
    for item in &board.design.stackup.items {
        match item.item_type {
            StackupItemType::Copper if item.layer == track.layer => {
                passed = true;
                height = 0;
            }
            StackupItemType::Copper if passed => {
                after = Some(height);
                break;
            }
            StackupItemType::Copper => height = 0,
            StackupItemType::Dielectric => {
                height += item.sublayers.iter().map(|sublayer| sublayer.thickness).sum::<i32>();
                if !passed {
                    before = Some(height);
                }
            }
            _ => {}
        }
    }
    before.into_iter().chain(after).filter(|&height| passed && height > 0).min()
}

fn path_length(legs: &[Leg], pattern: &Track) -> f64 {
    let track = |leg: &Leg| Track { start: leg.start, mid: leg.mid, end: leg.end, ..pattern.clone() };
    legs.iter().map(|leg| track_length(&track(leg))).sum()
}

fn cut_off(board: &Board, trace: &Trace, pattern: &Track, legs: &[Leg]) -> Option<V2> {
    let vias = board.tracks.iter().filter_map(|item| match item {
        BoardTrack::Via(via) if via.net == pattern.net && via.is_on_layer(pattern.layer, board) => Some(via.pos),
        _ => None,
    });
    let pads = board.footprints.iter().flat_map(|footprint| &footprint.pads).filter(|pad| pad.net == pattern.net);
    let pads = pads.map(|pad| (pad, pad.shape_pos(pattern.layer))).filter(|(pad, at)| pad.hit_test_on_layer(*at, 0, pattern.layer, board.design.max_error)).map(|(_, at)| at);
    let others = every_track(board).filter(|(index, track)| track.net == pattern.net && track.layer == pattern.layer && !trace.tracks.contains(index));
    let ends = others.flat_map(|(_, track)| ends_of(track));
    let covers = |legs: &[Leg], at: V2| legs.iter().any(|leg| Track { start: leg.start, mid: leg.mid, end: leg.end, ..pattern.clone() }.hit_test(at, 0));
    vias.chain(pads).chain(ends).find(|&at| covers(&trace.path, at) && !covers(legs, at))
}

fn turned(path: &[Leg]) -> Vec<Leg> {
    path.iter().rev().map(|leg| Leg { start: leg.end, mid: leg.mid, end: leg.start }).collect()
}

fn shaped(board: &Board, trace: &Trace, request: &Request) -> Result<Shaped, TraceError> {
    let tracks = || trace.tracks.iter().filter_map(|&index| track_at(board, index));
    let pattern = tracks().next().expect("a trace has a track").clone();
    if let Some(other) = tracks().find(|track| track.width != pattern.width) {
        return Err(TraceError::Widths(pattern.width, other.width));
    }
    let length: f64 = tracks().map(track_length).sum();
    let taper = request.taper.filter(|taper| taper.width != pattern.width);
    if let Some(taper) = taper.filter(|taper| f64::from(taper.length) > length) {
        return Err(TraceError::TaperTooLong { length: taper.length, trace: length });
    }
    let corners = match request.corners {
        CornerChoice::Round => Corners::Round,
        CornerChoice::Square => Corners::Square,
        CornerChoice::Miter(percent) => Corners::Miter(percent),
        CornerChoice::Adaptive { height } => Corners::Adaptive(f64::from(height.or_else(|| dielectric_height(board, &pattern)).ok_or(TraceError::NoHeight)?)),
        CornerChoice::Curve { radius } => Corners::Curve(radius.unwrap_or_else(|| pattern.width.saturating_mul(RADIUS_IN_WIDTHS))),
    };
    let path = if request.from_other_end { turned(&trace.path) } else { trace.path.clone() };
    if let Corners::Curve(radius) = corners
        && let Some(at) = cut_off(board, trace, &pattern, &curved(&path, radius).0)
    {
        return Err(TraceError::CutsOff(at));
    }
    let ids = tracks().map(|track| track.uuid).collect();
    let limited = |corners: &[super::line_shape::Corner]| corners.iter().filter(|corner| corner.limited).count();
    if request.ends == Ends::Round && taper.is_none() {
        match corners {
            Corners::Round => return Err(TraceError::Plain),
            Corners::Curve(radius) => {
                let (legs, corners) = curved(&path, radius);
                let length = path_length(&legs, &pattern);
                return Ok(Shaped { pattern, tracks: ids, length, made: Made::Tracks(legs), limited: limited(&corners), cuts: Vec::new() });
            }
            _ => {}
        }
    }
    let length = if let Corners::Curve(radius) = corners { path_length(&curved(&path, radius).0, &pattern) } else { length };
    let made = outline(&Line { path, width: pattern.width, taper, ends: request.ends, corners }, board.design.max_error);
    let cuts = made.corners.iter().map(|corner| corner.cut_percent).filter(|&cut| cut > 0.0).collect();
    Ok(Shaped { pattern, tracks: ids, length, limited: limited(&made.corners), cuts, made: Made::Copper(made) })
}

pub fn plan(board: &Board, request: &Request) -> Result<Vec<Shaped>, TraceError> {
    let chosen = chosen_tracks(board, &request.ids, request.whole);
    if chosen.is_empty() {
        return Err(TraceError::NoTracks);
    }
    traces(board, &chosen)?.iter().map(|trace| shaped(board, trace, request)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bend(more: &str) -> Result<Vec<Shaped>, TraceError> {
        let id = |last: u8| format!("aaaaaaaa-0000-4000-8000-00000000000{last}");
        let track = |last: u8, points: &str| format!("(segment {points} (width 0.5) (layer \"F.Cu\") (net 1) (uuid \"{}\"))", id(last));
        let tracks = track(1, "(start 100 100) (end 110 100)") + &track(2, "(start 110 100) (end 110 110)");
        let layers = "(layers (0 \"F.Cu\" signal) (2 \"B.Cu\" signal))";
        let board = crate::pcb::parse_board(&format!("(kicad_pcb (version 20241229) (generator \"test\") {layers} (net 0 \"\") (net 1 \"A\") {tracks} {more})")).expect("the board loads");
        let ids = board.tracks.iter().filter_map(|item| if let BoardTrack::Track(track) = item { Some(track.uuid) } else { None }).take(2).collect();
        plan(&board, &Request { ids, whole: false, ends: Ends::Round, corners: CornerChoice::Curve { radius: Some(5_000_000) }, taper: None, from_other_end: false })
    }

    #[test]
    fn a_curved_corner_never_takes_the_trace_off_a_via_or_a_branch() {
        let via = |x: i32, layers: &str| format!("(via blind (at {x} 100) (size 0.8) (drill 0.4) (layers {layers}) (net 1))");
        let through = "\"F.Cu\" \"B.Cu\"";
        let arcs = |made: &[Shaped]| made.iter().map(|shaped| if let Made::Tracks(legs) = &shaped.made { legs.iter().filter(|leg| leg.mid.is_some()).count() } else { 0 }).sum::<usize>();
        let free = bend("").unwrap();
        assert_eq!((free.len(), arcs(&free)), (1, 1));
        for joined in [via(110, through), "(segment (start 110 100) (end 120 100) (width 0.5) (layer \"F.Cu\") (net 1))".to_string()] {
            let made = bend(&joined).unwrap();
            assert_eq!((made.len(), arcs(&made)), (2, 0), "{joined}");
        }
        assert_eq!(bend(&via(108, through)).err(), Some(TraceError::CutsOff(V2::new(108_000_000, 100_000_000))));
        assert_eq!(bend(&via(103, through)).map(|made| arcs(&made)), Ok(1));
    }
}
