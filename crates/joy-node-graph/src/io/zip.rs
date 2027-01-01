// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

//! A minimal ZIP writer: stored (uncompressed) entries, which every unzip tool reads. Exports are mostly PNGs (already
//! compressed) and raw height payloads, so deflating again would buy little. The reader reads what the writer writes,
//! for tests.

const LOCAL_HEADER: u32 = 0x0403_4b50;
const CENTRAL_HEADER: u32 = 0x0201_4b50;
const END_OF_CENTRAL_DIRECTORY: u32 = 0x0605_4b50;
const VERSION: u16 = 20;
const UTF8_NAMES: u16 = 0x0800;

// Years an MS-DOS date can hold.
const DOS_FIRST_YEAR: u16 = 1980;
const DOS_LAST_YEAR: u16 = 2107;

// Calendar lengths for turning Unix time into a date: 400 Gregorian years make one era.
const SECONDS_PER_DAY: u64 = 86_400;
const DAYS_PER_ERA: u64 = 146_097;

/// One file in an archive. Names may contain `/` for folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZipEntry {
    /// The file's path in the archive.
    pub name: String,
    /// The file's bytes.
    pub data: Vec<u8>,
}

impl ZipEntry {
    /// A file called `name` holding `data`.
    pub fn new(name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        ZipEntry {
            name: name.into(),
            data: data.into(),
        }
    }
}

/// The date and time an archive stamps on its entries. ZIP stores a wall clock without a time zone, in steps of two
/// seconds, from 1980 to 2107.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZipTimestamp {
    /// Calendar year.
    pub year: u16,
    /// Month, from 1 to 12.
    pub month: u8,
    /// Day of the month, from 1 to 31.
    pub day: u8,
    /// Hour, from 0 to 23.
    pub hour: u8,
    /// Minute, from 0 to 59.
    pub minute: u8,
    /// Second, from 0 to 59.
    pub second: u8,
}

impl ZipTimestamp {
    /// The UTC date and time `seconds` after the Unix epoch.
    pub fn from_unix_seconds(seconds: u64) -> Self {
        let (days, second_of_day) = (seconds / SECONDS_PER_DAY, seconds % SECONDS_PER_DAY);

        // Count days from March 1st of year 0, so leap days end a year and every 400-year era has the same length.
        let days = days + 719_468;
        let era = days / DAYS_PER_ERA;
        let day_of_era = days % DAYS_PER_ERA;
        let year_of_era = (day_of_era - (day_of_era / 1_460) + (day_of_era / 36_524) - (day_of_era / 146_096)) / 365;
        let day_of_year = day_of_era - ((365 * year_of_era) + (year_of_era / 4) - (year_of_era / 100));
        let march_month = ((5 * day_of_year) + 2) / 153;
        let day = day_of_year - (((153 * march_month) + 2) / 5) + 1;
        let month = if march_month < 10 { march_month + 3 } else { march_month - 9 };
        let year = year_of_era + (era * 400) + u64::from(month <= 2);

        ZipTimestamp {
            year: year as u16,
            month: month as u8,
            day: day as u8,
            hour: (second_of_day / 3_600) as u8,
            minute: ((second_of_day / 60) % 60) as u8,
            second: (second_of_day % 60) as u8,
        }
    }

    /// The MS-DOS time and date words ZIP headers hold.
    fn to_dos(self) -> (u16, u16) {
        let time = (u16::from(self.hour) << 11) | (u16::from(self.minute) << 5) | (u16::from(self.second) / 2);
        let years = self.year.saturating_sub(DOS_FIRST_YEAR).min(DOS_LAST_YEAR - DOS_FIRST_YEAR);
        (time, (years << 9) | (u16::from(self.month) << 5) | u16::from(self.day))
    }
}

/// Why an archive couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ZipError {
    /// The bytes don't end like an archive.
    #[error("Not a ZIP archive (or it has a comment).")]
    NotZip,
    /// The archive points past its own end.
    #[error("The ZIP archive is truncated.")]
    Truncated,
    /// An entry uses a compression method; carries the entry's name.
    #[error("“{0}” is compressed; only stored entries can be read.")]
    Compressed(String),
}

/// Bundles entries into a ZIP archive, every entry stamped with `modified`. The same bytes the retired TypeScript version's `createZip` wrote.
pub fn create_zip(entries: &[ZipEntry], modified: ZipTimestamp) -> Vec<u8> {
    let (time, date) = modified.to_dos();

    let mut archive = Vec::new();
    let mut central = Vec::new();
    for entry in entries {
        let name = entry.name.as_bytes();
        let checksum = super::crc32(&entry.data);
        let size = entry.data.len() as u32;
        let offset = archive.len() as u32;

        put32(&mut archive, LOCAL_HEADER);
        put16(&mut archive, VERSION);
        put16(&mut archive, UTF8_NAMES);
        put16(&mut archive, 0); // stored
        put16(&mut archive, time);
        put16(&mut archive, date);
        put32(&mut archive, checksum);
        put32(&mut archive, size);
        put32(&mut archive, size);
        put16(&mut archive, name.len() as u16);
        put16(&mut archive, 0);
        archive.extend_from_slice(name);
        archive.extend_from_slice(&entry.data);

        put32(&mut central, CENTRAL_HEADER);
        put16(&mut central, VERSION);
        put16(&mut central, VERSION);
        put16(&mut central, UTF8_NAMES);
        put16(&mut central, 0);
        put16(&mut central, time);
        put16(&mut central, date);
        put32(&mut central, checksum);
        put32(&mut central, size);
        put32(&mut central, size);
        put16(&mut central, name.len() as u16);
        central.extend_from_slice(&[0; 12]); // extra and comment lengths, disk, attributes
        put32(&mut central, offset);
        central.extend_from_slice(name);
    }

    let central_offset = archive.len() as u32;
    let central_size = central.len() as u32;
    archive.extend_from_slice(&central);
    put32(&mut archive, END_OF_CENTRAL_DIRECTORY);
    put32(&mut archive, 0); // disk numbers
    put16(&mut archive, entries.len() as u16);
    put16(&mut archive, entries.len() as u16);
    put32(&mut archive, central_size);
    put32(&mut archive, central_offset);
    put16(&mut archive, 0);
    archive
}

/// The entries of an archive of stored entries without a comment (what [`create_zip`] writes), in order.
pub fn read_zip(archive: &[u8]) -> Result<Vec<ZipEntry>, ZipError> {
    let end = archive.len().checked_sub(22).ok_or(ZipError::NotZip)?;
    if get32(archive, end)? != END_OF_CENTRAL_DIRECTORY {
        return Err(ZipError::NotZip);
    }
    let count = get16(archive, end + 10)?;
    let mut central = get32(archive, end + 16)? as usize;
    let mut entries = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        if get32(archive, central)? != CENTRAL_HEADER {
            return Err(ZipError::Truncated);
        }
        let method = get16(archive, central + 10)?;
        let size = get32(archive, central + 24)? as usize;
        let name_length = usize::from(get16(archive, central + 28)?);
        let extra_length = usize::from(get16(archive, central + 30)?);
        let comment_length = usize::from(get16(archive, central + 32)?);
        let local = get32(archive, central + 42)? as usize;
        let name_bytes = archive.get(central + 46..central + 46 + name_length).ok_or(ZipError::Truncated)?;
        let name = String::from_utf8_lossy(name_bytes).into_owned();
        if method != 0 {
            return Err(ZipError::Compressed(name));
        }
        let start = local + 30 + usize::from(get16(archive, local + 26)?) + usize::from(get16(archive, local + 28)?);
        let data = archive.get(start..start + size).ok_or(ZipError::Truncated)?.to_vec();
        entries.push(ZipEntry {
            name,
            data,
        });
        central += 46 + name_length + extra_length + comment_length;
    }
    Ok(entries)
}

fn put16(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn get16(bytes: &[u8], at: usize) -> Result<u16, ZipError> {
    let slice = bytes.get(at..at + 2).ok_or(ZipError::Truncated)?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

fn get32(bytes: &[u8], at: usize) -> Result<u32, ZipError> {
    let slice = bytes.get(at..at + 4).ok_or(ZipError::Truncated)?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

#[cfg(test)]
#[path = "zip.test.rs"]
mod tests;
