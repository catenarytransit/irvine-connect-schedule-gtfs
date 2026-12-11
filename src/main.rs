use csv::Writer;
use gtfs_structures::{Agency, Calendar, CalendarDate, Exception, Gtfs, RawStopTime, RawTrip, Route, RouteType, Stop, TimepointType};
use rgb::RGB8;
use std::collections::HashMap;
use std::error::Error;
use std::fs;
use jiff::{civil::{Date, Time}, ToSpan};

mod data;

#[derive(Debug, serde::Deserialize)]
struct RawShape {
    shape_id: String,
    shape_pt_lat: f64,
    shape_pt_lon: f64,
    shape_pt_sequence: u32,
    #[serde(deserialize_with = "csv::invalid_option")]
    shape_dist_traveled: Option<f64>,
}

#[derive(Debug, serde::Deserialize)]
struct RawStop {
    stop_id: String,
    stop_name: String,
    stop_lat: f64,
    stop_lon: f64,
}

fn main() -> Result<(), Box<dyn Error>> {
    generate()?;
    // Read back the completed feed before it can be packaged or published.
    Gtfs::from_path("gtfs")?;
    Ok(())
}

fn generate() -> Result<(), Box<dyn Error>> {
    // 1. Load Input Data
    let mut stops_rdr = csv::Reader::from_path("input/stops.txt")?;
    let stops: Vec<RawStop> = stops_rdr.deserialize().collect::<Result<_, _>>()?;

    let mut shapes_rdr = csv::Reader::from_path("input/shapes.txt")?;
    let shapes: Vec<RawShape> = shapes_rdr.deserialize().collect::<Result<_, _>>()?;

    // 2. Load Stop Sequence from File
    let stop_seq_content = fs::read_to_string("input/stop_id_sequence.txt")?;
    let stop_sequence_ids: Vec<String> = stop_seq_content
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    if stop_sequence_ids.is_empty() {
        return Err("input/stop_id_sequence.txt is empty".into());
    }

    // Map stop_id to RawStop for easy lookup
    let stop_map: HashMap<String, &RawStop> = stops.iter()
        .map(|s| (s.stop_id.clone(), s))
        .collect();

    // 3. Prepare GTFS Output
    fs::create_dir_all("gtfs")?;

    // Agency
    let mut w = Writer::from_path("gtfs/agency.txt")?;
    w.serialize(Agency {
        id: Some("IC".to_string()),
        name: "Irvine Connect".to_string(),
        url: "https://www.cityofirvine.org/irvine-connect".to_string(),
        timezone: "America/Los_Angeles".to_string(),
        ..Default::default()
    })?;

    w.flush()?;

    // Calendar
    let mut w = Writer::from_path("gtfs/calendar.txt")?;
    w.serialize(Calendar {
        id: "Weekday".to_string(),
        monday: true, tuesday: true, wednesday: true, thursday: true, friday: true, saturday: false, sunday: false,
        start_date: Date::new(2025, 1, 1)?, end_date: Date::new(2026, 12, 31)?,
    })?;
    w.serialize(Calendar {
        id: "Weekend".to_string(),
        monday: false, tuesday: false, wednesday: false, thursday: false, friday: false, saturday: true, sunday: true,
        start_date: Date::new(2025, 1, 1)?, end_date: Date::new(2026, 12, 31)?,
    })?;

    w.flush()?;

    // Calendar Dates (Holidays)
    let mut w = Writer::from_path("gtfs/calendar_dates.txt")?;
    let holidays = vec![
        "20260101", // New Year's Day
        "20260525", // Memorial Day
        "20260704", // Independence Day
        "20261126", // Thanksgiving
        "20261225", // Christmas
    ];

    for date in holidays {
        w.serialize(CalendarDate {
            service_id: "Weekday".to_string(),
            date: Date::strptime("%Y%m%d", date)?,
            exception_type: Exception::Deleted,
        })?;
    }

    w.flush()?;

    // Routes - Copy from input or hardcode
    let mut w = Writer::from_path("gtfs/routes.txt")?;
    w.serialize(Route {
        id: "5956".to_string(),
        agency_id: Some("IC".to_string()),
        short_name: Some("IC".to_string()),
        long_name: Some("Irvine Connect".to_string()),
        route_type: RouteType::Bus,
        color: Some(RGB8::new(0, 171, 214)),
        text_color: Some(RGB8::new(255, 255, 255)),
        ..Default::default()
    })?;

    w.flush()?;

    // Shapes - Just copy provided shapes
    fs::copy("input/shapes.txt", "gtfs/shapes.txt")?;

    // Stops - Just copy provided stops
    let mut w = Writer::from_path("gtfs/stops.txt")?;
    for stop in &stops {
        w.serialize(Stop {
            id: stop.stop_id.clone(),
            name: Some(stop.stop_name.clone()),
            latitude: Some(stop.stop_lat),
            longitude: Some(stop.stop_lon),
            ..Default::default()
        })?;
    }

    w.flush()?;

    // Trips & Stop Times
    let mut trips_w = Writer::from_path("gtfs/trips.txt")?;
    let mut st_w = Writer::from_path("gtfs/stop_times.txt")?;

    let trip_inputs = data::get_trips();

    for trip_input in trip_inputs {
        trips_w.serialize(RawTrip {
            route_id: "5956".to_string(),
            service_id: trip_input.service_id.to_string(),
            id: trip_input.trip_id.clone(),
            shape_id: Some("63618".to_string()),
            block_id: Some(trip_input.block_id.to_string()),
            ..Default::default()
        })?;

        // Construct the sequence of stops for this trip using the file input
        // Since the file might contain multiple loops (172 lines vs 86 stops), 
        // we can use the whole sequence and find the subsequence that matches the timepoints.
        
        let mut trip_stops_sequence: Vec<&RawStop> = Vec::new();
        for id in &stop_sequence_ids {
            if let Some(stop) = stop_map.get(id) {
                trip_stops_sequence.push(stop);
            } else {
                 println!("Warning: Stop ID {} in sequence file not found in stops.txt", id);
            }
        }


        // Now we assign times.
        // Collect all timepoints for this trip.
        // Map them to the indices in `trip_stops_sequence`.
        
        // Strategy: Iterate through `trip_stops_sequence`.
        // Maintain a pointer to current `trip_input.stops` (timepoints).
        // If current stop matches current timepoint, assign time and advance pointer.
        // (Be careful with Duplicate Stop IDs like Dock 4 appearing at start and end).

        
        // Optimization: Pre-calculate indices of timepoints in the Sequence to avoid greedy mismatch
        // (e.g. if Dock 4 appears twice, map 1st timepoint to 1st occurrence, last to last).
        
        // Map each timepoint in `trip_input.stops` to an index in `trip_stops_sequence`.
        let mut key_indices = Vec::new();
        let mut last_search_idx = 0;
        
        for (tp_id_u32, _) in &trip_input.stops {
             let tp_id = tp_id_u32.to_string();
             // Search for this stop in trip_stops_sequence starting from last_search_idx
             if let Some(pos) = trip_stops_sequence.iter().skip(last_search_idx).position(|s| s.stop_id == tp_id) {
                 let absolute_pos = last_search_idx + pos;
                 key_indices.push(absolute_pos);
                 last_search_idx = absolute_pos + 1; // Ensure strict ordering
             } else {
                 println!("Error: Timepoint {} not found in projected sequence after index {}", tp_id, last_search_idx);
                 key_indices.push(last_search_idx); // Fallback to avoid crash, but bad data
             }
        }
        
        // Now interpolate.
        // For segments between timepoints.
        for i in 0..key_indices.len()-1 {
            let start_idx = key_indices[i];
            let end_idx = key_indices[i+1];
            
            let start_time_str = trip_input.stops[i].1.clone().unwrap();
            let end_time_str = trip_input.stops[i+1].1.clone().unwrap();
            
            let start_time = Time::strptime("%H:%M:%S", &start_time_str).unwrap();
            let end_time = Time::strptime("%H:%M:%S", &end_time_str).unwrap();
            
            let duration = end_time.duration_since(start_time);
            let num_segments = (end_idx - start_idx) as i64;
            
            for j in 0..=num_segments {
                let current_idx = start_idx + j as usize;
                
                // If we are at the very last point of the whole trip, handle it later or now?
                // The loop handles start to end-1. The last point of segment is start of next.
                // We add stop times for start..end (exclusive of end? No, inclusive?)
                // Standard approach: Add start of segment. Intermediate. 
                // Don't add end of segment (it will be start of next), UNLESS it's the last segment.
                
                if current_idx == end_idx && i < key_indices.len() - 2 {
                    continue; // Skip end of segment, let next segment handle it
                }
                
                // Calculate time
                let added_mins = if num_segments > 0 {
                    (duration.as_secs() / 60) * j / num_segments
                } else {
                    0
                };
                let current_time = start_time.wrapping_add(added_mins.minutes());
                let time_seconds = u32::from(current_time.hour() as u8) * 3600
                    + u32::from(current_time.minute() as u8) * 60
                    + u32::from(current_time.second() as u8);
                
                let stop_id = trip_stops_sequence[current_idx].stop_id.clone();
                let timepoint = if current_idx == start_idx || current_idx == end_idx {
                    TimepointType::Exact
                } else {
                    TimepointType::Approximate
                };
                
                // Determine headsign
                let forced_headsign = if let Some((last_stop_id_int, _)) = trip_input.stops.last() {
                     if last_stop_id_int.to_string() == "157625" {
                         Some("Yale Ave @ Irvine Blvd")
                     } else {
                         None
                     }
                } else {
                    None
                };

                let headsign = if let Some(h) = forced_headsign {
                    h.to_string()
                } else {
                    // Sequence of 86 stops. Split at index 45 (stop 198259).
                    let idx_in_loop = current_idx % 86;
                    if idx_in_loop < 45 {
                        "Northwood High School".to_string()
                    } else {
                        "Irvine Station".to_string()
                    }
                };

                st_w.serialize(RawStopTime {
                    trip_id: trip_input.trip_id.clone(),
                    arrival_time: Some(time_seconds),
                    departure_time: Some(time_seconds),
                    stop_id,
                    stop_sequence: (current_idx + 1) as u32,
                    stop_headsign: Some(headsign),
                    timepoint,
                    ..Default::default()
                })?;
            }
        }
        
    }

    trips_w.flush()?;
    st_w.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_schedule_round_trips_through_gtfs_structures() {
        generate().unwrap();
        let feed = Gtfs::from_path("gtfs").unwrap();
        let expected = data::get_trips();
        assert_eq!(feed.trips.len(), expected.len());
        assert_eq!(feed.routes.len(), 1);
        assert!(feed.routes.contains_key("5956"));
        assert!(feed.shapes.contains_key("63618"));
        assert!(feed.calendar.contains_key("Weekday"));
        assert!(feed.calendar.contains_key("Weekend"));
        for input in expected {
            let trip = &feed.trips[&input.trip_id];
            assert_eq!(trip.route_id, "5956");
            assert_eq!(trip.service_id, input.service_id);
            assert_eq!(trip.block_id.as_deref(), Some(input.block_id));
            assert_eq!(trip.shape_id.as_deref(), Some("63618"));
            let exact: Vec<_> = trip.stop_times.iter()
                .filter(|st| matches!(st.timepoint, TimepointType::Exact))
                .map(|st| (st.stop.id.as_str(), st.departure_time.unwrap()))
                .collect();
            assert_eq!(exact.len(), input.stops.len());
            for ((id, seconds), (expected_id, time)) in exact.iter().zip(input.stops.iter()) {
                let t = Time::strptime("%H:%M:%S", time.as_deref().unwrap()).unwrap();
                let expected_seconds = t.hour() as u32 * 3600 + t.minute() as u32 * 60 + t.second() as u32;
                assert_eq!(*id, expected_id.to_string().as_str());
                assert_eq!(*seconds, expected_seconds);
            }
            assert!(trip.stop_times.windows(2).all(|w|
                w[0].stop_sequence < w[1].stop_sequence &&
                w[0].departure_time <= w[1].arrival_time
            ));
        }
    }
}
