# Migrating to omniparse 0.6

0.6 removes two unmaintained dependencies and one deprecated function.
Extraction results, and the CLI's JSON, YAML and text output, are unchanged.

## Dates are `jiff::Timestamp` (was `chrono::DateTime<Utc>`)

chrono is unmaintained (RUSTSEC-2026-0543).

| 0.5 | 0.6 |
|---|---|
| `MetadataValue::DateTime(chrono::DateTime<Utc>)` | `MetadataValue::DateTime(jiff::Timestamp)` |
| `Metadata::created() -> Option<DateTime<Utc>>` | `Metadata::created() -> Option<jiff::Timestamp>` |
| `Metadata::modified() -> Option<DateTime<Utc>>` | `Metadata::modified() -> Option<jiff::Timestamp>` |

Add `jiff = "1"` to use the values, or (from 0.6.1) name them through the re-export `omniparse::jiff::Timestamp`. Common conversions:

| chrono | jiff |
|---|---|
| `dt.to_rfc3339()` (`…+00:00`) | `ts.strftime("%Y-%m-%dT%H:%M:%S%.f%:z").to_string()`, or `ts.to_string()` for `…Z` |
| `dt.timestamp()` | `ts.as_second()` |
| `dt.to_string()` (`2024-01-15 10:30:00 UTC`) | `ts.strftime("%Y-%m-%d %H:%M:%S UTC").to_string()`; `ts.to_string()` now gives `2024-01-15T10:30:00Z` |
| `Utc.with_ymd_and_hms(2024, 1, 15, 10, 30, 0).unwrap()` | `"2024-01-15T10:30:00Z".parse::<jiff::Timestamp>().unwrap()` |

If you need a `chrono` value during the move: `chrono::DateTime::from_timestamp(ts.as_second(), ts.subsec_nanosecond() as u32)`.

Serialized dates keep their format: a date is still the RFC 3339 string `"2024-01-15T10:30:00Z"`. JSON written by 0.6 reads in 0.5, and JSON saved by 0.5 reads in 0.6, with one exception (below).

jiff's range ends at 9999-12-30T22:00:00Z. A later date (only possible from corrupt input) is now left out of the metadata. That range also affects reading JSON saved by 0.5: a date after 9999-12-30T22:00:00Z (such as the placeholder `9999-12-31T23:59:59Z`) fails to deserialize, and because the date sits in the metadata map, the whole `ExtractionResult` fails, not just that field.

Fractional seconds print with as few digits as needed (`.5`), where chrono's `to_rfc3339` printed 3, 6 or 9 (`.500`). omniparse's own dates are whole seconds, so its output is unaffected; this only matters for values you construct yourself.

## `MetadataValue` is `#[non_exhaustive]`

New variants can now be added without a breaking release. A `match` over every variant needs a wildcard arm:

    match value {
        MetadataValue::Text(s) => …,
        // …
        _ => …,
    }

## `ocr::shared_engine()` removed

Deprecated since 0.4.2. Use `ocr::try_shared_engine()`, which returns the configuration error instead of panicking:

    let engine = omniparse::ocr::try_shared_engine()?;

## CLI YAML

`--format yaml` is now written by `serde_norway` (a maintained fork of the unmaintained `serde_yaml`); the output is byte-identical.
