//! `hand-set-quantity` and `unit-in-cells` over the ways people write units: one document a table, a case a line, so
//! each engine runs once. A case names the quantity reported on its line, or nothing.

use satex::analysis::machine::Machine;
use satex::project::config::{Config, Engine, Load};

use crate::support::installed;

/// The first word of each finding of `code` on each case's line, and the rows.
fn run(
    name: &str,
    engine: Engine,
    code: &str,
    cases: &[(&str, &str)],
) -> Vec<serde_json::Map<String, serde_json::Value>> {
    let preamble = "\\documentclass{article}\n\\usepackage{siunitx,tabularx,longtable,booktabs}\n\\begin{document}\n";
    let body: String = cases.iter().map(|(source, _)| format!("{source}\n\n")).collect();
    let document = format!("{preamble}{body}\\end{{document}}\n");
    let directory = crate::support::tmp_root().join("satex-unit-cases").join(format!("{name}-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let main = directory.join("main.tex");
    std::fs::write(&main, &document).unwrap();
    let load = Load { classes: true, ..Default::default() };
    let cfg = Config { load, engine: Some(engine), ..crate::support::config() };
    let analysis = Machine::analyze(&document, Some(&main), &cfg);
    let rows: Vec<_> = satex::linter::lint(&analysis).into_iter().filter(|r| r["code"] == code).collect();
    let _ = std::fs::remove_dir_all(&directory);
    let first = preamble.lines().count() as u64 + 1;
    let wrong: Vec<String> = cases
        .iter()
        .enumerate()
        .filter_map(|(i, (source, expected))| {
            let line = first + 2 * i as u64;
            let found: Vec<&str> = rows
                .iter()
                .filter(|r| r["line"].as_u64() == Some(line))
                .filter_map(|r| r["message"].as_str())
                .map(|message| match code {
                    "unit-in-cells" => message.split('`').nth(1).unwrap_or_default(),
                    _ => message.split(' ').next().unwrap_or_default(),
                })
                .collect();
            (found.join(" ") != *expected).then(|| format!("{source}: {found:?}, not {expected:?}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    rows
}

#[test]
fn units_as_people_write_them_are_reported() {
    if !installed() {
        return;
    }
    let cases = [
        ("A 2ms.", "2ms"),
        ("A 1.5kg.", "1.5kg"),
        ("A 50Hz.", "50Hz"),
        ("A 3kV.", "3kV"),
        ("A 10mA.", "10mA"),
        ("A 5MW.", "5MW"),
        ("A 7dB.", "7dB"),
        ("A 7dB(A).", "7dB"),
        ("A 3dBm.", "3dBm"),
        ("A 5l.", "5l"),
        ("A 2L.", "2L"),
        ("A 3mL.", "3mL"),
        ("A 12kWh.", "12kWh"),
        ("A 4MiB.", "4MiB"),
        ("A 10GiB.", "10GiB"),
        ("A 8KiB.", "8KiB"),
        ("A 3bit.", "3bit"),
        ("A 3Mbit.", "3Mbit"),
        ("A 5ppm.", "5ppm"),
        ("A 60fps.", "60fps"),
        ("A 300px.", "300px"),
        ("A 20°C.", "20°C"),
        ("A 45°.", "45°"),
        ("A 3°F.", "3°F"),
        ("A 5µm.", "5µm"),
        ("A 3µA.", "3µA"),
        ("A 4m/s.", "4m/s"),
        ("A 9m/s².", "9m/s²"),
        ("A 2kg/m³.", "2kg/m³"),
        ("A 5km/h.", "5km/h"),
        ("A 3Mbit/s.", "3Mbit/s"),
        ("A 3MBit/s.", "3MBit/s"),
        ("A 2~ms.", "2ms"),
        ("A \\(2\\,\\mathrm{ms}\\).", "2ms"),
        ("A 5\\%.", "5%"),
        ("A 20\\,\\textdegree C.", "20°C"),
        ("A 45\\textdegree.", "45°"),
        ("A 30\\,ms.", "30ms"),
        ("A 100mm.", "100mm"),
        ("A 7cm.", "7cm"),
        ("A 6ns.", "6ns"),
        ("A 2GHz.", "2GHz"),
        ("A 4TB.", "4TB"),
        ("A 9mol.", "9mol"),
        ("A 2min.", "2min"),
        ("A 3h.", "3h"),
        ("A 5d.", "5d"),
        ("A 2eV.", "2eV"),
        ("A 4Pa.", "4Pa"),
        ("A 6J.", "6J"),
        ("A 2lm.", "2lm"),
        ("A 3lx.", "3lx"),
        ("A 4Bq.", "4Bq"),
        ("A 5Gy.", "5Gy"),
        ("A 6Sv.", "6Sv"),
        ("A 2rad.", "2rad"),
        ("A 2Da.", "2Da"),
        ("A 1bar.", "1bar"),
        ("A 2ha.", "2ha"),
    ];
    let rows = run("speak", Engine::PdfTeX, "hand-set-quantity", &cases);
    let text = serde_json::to_string(&rows).unwrap();
    for written in [
        "{4}{m/s}",
        "{9}{m/s^2}",
        "{12}{kWh}",
        "{3}{\\\\degree F}",
        "{20}{\\\\degreeCelsius}",
        "{10}{\\\\gibi\\\\byte}",
    ] {
        assert!(text.contains(written), "no fix writes {written}");
    }
}

#[test]
fn signs_only_a_unicode_engine_reads_are_reported() {
    if !installed() {
        return;
    }
    let cases = [
        ("A 5μm.", "5μm"),
        ("A 3Ω.", "3Ω"),
        ("A 3kΩ.", "3kΩ"),
        ("A 3Ω.", "3Ω"),
        ("A 3Å.", "3Å"),
        ("A 20℃.", "20℃"),
        ("A 5‰.", "5‰"),
        ("A 5m·s⁻¹.", "5m·s⁻¹"),
    ];
    run("unicode", Engine::LuaTeX, "hand-set-quantity", &cases);
}

#[test]
fn what_is_no_unit_stays_quiet() {
    if !installed() {
        return;
    }
    let cases = [
        ("The 1980s.", ""),
        ("H2O.", ""),
        ("The 2nd.", ""),
        ("A 3rd.", ""),
        ("The 1st.", ""),
        ("The 5th.", ""),
        ("3D printing.", ""),
        ("On 5G.", ""),
        ("100s of them.", ""),
        ("Commit 10d214f.", ""),
        ("\\(2N+1\\).", ""),
        ("\\(\\frac{1}{2}m\\).", ""),
        ("A 2 ms delay.", ""),
        ("A 5 µm gap.", ""),
        ("At 20 °C.", ""),
        ("A 3 kg load.", ""),
        ("At 12 V.", ""),
        ("A \\qty{2}{\\milli\\second}.", ""),
        ("A \\qty{20}{\\degreeCelsius}.", ""),
        ("A \\SI{3}{\\volt}.", ""),
        ("A \\ang{45}.", ""),
        ("A \\num{5}.", ""),
        ("A \\unit{\\metre}.", ""),
        ("A \\si{\\metre}.", ""),
        ("A \\qty{4}{m/s}.", ""),
        ("A 12pt gap.", ""),
        ("A 3pc gap.", ""),
        ("A 2in gap.", ""),
        ("A 1em gap.", ""),
        ("A 2ex gap.", ""),
        ("The '90s.", ""),
        ("For 5€.", ""),
        ("For 3\\$.", ""),
        ("With 4cats.", ""),
        ("With 7dogs.", ""),
        ("A 2x gain.", ""),
        ("With 4pcs.", ""),
        ("With 3reps.", ""),
        ("Version 2.0beta.", ""),
        ("Code 0x1F.", ""),
        ("Norm ISO9001.", ""),
        ("On A4.", ""),
        ("A B2B firm.", ""),
        ("A 4a/b case.", ""),
        ("A 1a item.", ""),
        ("A 2and.", ""),
        ("In section 3b.", ""),
        ("A ratio 3:1.", ""),
        ("A half 1/2.", ""),
        ("In 2019/20.", ""),
        ("A \\(3x\\) term.", ""),
        ("A \\(10^3\\).", ""),
        ("Room 10 000.", ""),
        ("Run 4m/day.", ""),
        ("A 2h/week habit.", ""),
        ("A 3mm2 area.", ""),
        ("A 4i here.", ""),
        ("A 7z file.", ""),
    ];
    run("quiet", Engine::PdfTeX, "hand-set-quantity", &cases);
}

#[test]
fn units_repeated_in_a_column_are_reported() {
    if !installed() {
        return;
    }
    let cases = [
        ("\\begin{tabular}{ll} A & T \\\\ a & 20°C \\\\ b & 30°C \\\\ \\end{tabular}", "°C"),
        ("\\begin{tabular}{ll} A & L \\\\ a & 5µm \\\\ b & 6 µm \\\\ \\end{tabular}", "µm"),
        ("\\begin{tabular}{ll} A & M \\\\ a & 3\\,kg \\\\ b & 4~kg \\\\ \\end{tabular}", "kg"),
        ("\\begin{tabular}{ll} A & W \\\\ a & $20^\\circ$ \\\\ b & $30^{\\circ}$ \\\\ \\end{tabular}", "°"),
        ("\\begin{tabular}{ll} A & T \\\\ a & 20\\,\\textdegree C \\\\ b & 3\\,$^\\circ$C \\\\ \\end{tabular}", "°C"),
        ("\\begin{tabular}{ll} A & R \\\\ a & 3 k$\\Omega$ \\\\ b & 4 k$\\Omega$ \\\\ \\end{tabular}", "kΩ"),
        ("\\begin{tabular}{ll} A & v \\\\ a & 5\\,m/s \\\\ b & 6 m/s \\\\ \\end{tabular}", "m/s"),
        ("\\begin{tabular}{ll} A & U \\\\ a & $1.5\\pm0.2$ V \\\\ b & $2\\pm1$ V \\\\ \\end{tabular}", "V"),
        ("\\begin{tabular}{ll} A & t \\\\ a & 2--3\\,ms \\\\ b & 4--5\\,ms \\\\ \\end{tabular}", "ms"),
        ("\\begin{tabular}{ll} A & P \\\\ a & 5\\,\\% \\\\ b & 6\\,\\% \\\\ \\end{tabular}", "%"),
        ("\\begin{tabular}{ll} N & U \\\\ 20 & °C \\\\ 30 & °C \\\\ \\end{tabular}", "°C"),
        ("\\begin{tabular}{r@{\\,}l} 20 & kg \\\\ 3 & kg \\\\ \\end{tabular}", "kg"),
        ("\\begin{tabularx}{5cm}{lX} A & T \\\\ a & 2 s \\\\ b & 3 s \\\\ \\end{tabularx}", "s"),
        ("\\begin{longtable}{ll} A & T \\\\ a & 2 GiB \\\\ b & 3 GiB \\\\ \\end{longtable}", "GiB"),
        (
            "\\begin{tabular}{ll} \\toprule A & T \\\\ \\midrule a & 2 Hz \\\\ b & 3 Hz \\\\ \\bottomrule \\end{tabular}",
            "Hz",
        ),
    ];
    let rows = run("cells", Engine::PdfTeX, "unit-in-cells", &cases);
    assert!(serde_json::to_string(&rows).unwrap().contains("`S` column"), "siunitx is loaded");
}

#[test]
fn units_named_once_or_no_units_stay_quiet() {
    if !installed() {
        return;
    }
    let table = |rows: &str| format!("\\begin{{tabular}}{{ll}} {rows} \\end{{tabular}}");
    let rows = [
        "A & Temp [°C] \\\\ a & 20 \\\\ b & 30 \\\\",
        "A & Speed (m/s) \\\\ a & 2 \\\\ b & 3 \\\\",
        "A & T / °C \\\\ a & 20 \\\\ b & 30 \\\\",
        "A & T in °C \\\\ a & 20 \\\\ b & 30 \\\\",
        "A & T \\\\ a & 5 ms \\\\ b & 2 s \\\\",
        "A & T \\\\ a & 5 ms \\\\ b & 2 \\\\",
        "A & T \\\\ a & 5 ms \\\\",
        "A & T \\\\ a & 3 cats \\\\ b & 4 cats \\\\",
        "A & T \\\\ a & 3 pcs \\\\ b & 4 pcs \\\\",
        "A & T \\\\ a & 3 \\\\ b & 4 \\\\",
        "A & T \\\\ a & ms \\\\ b & ms \\\\",
        "K & U \\\\ x & kg \\\\ y & kg \\\\",
        "A & T \\\\ a & 2nd \\\\ b & 3nd \\\\",
        "A & T \\\\ a & 5€ \\\\ b & 6€ \\\\",
        "A & T \\\\ a & \\qty{2}{\\second} \\\\ b & \\qty{3}{\\second} \\\\",
        "A & T \\\\ a & 5\\% \\\\ b & 6 \\\\",
        "\\multicolumn{2}{c}{Time in s} \\\\ a & 2 \\\\ b & 3 \\\\",
        "A & T \\\\ a & yes \\\\ b & no \\\\",
        "A & Year \\\\ a & 1980s \\\\ b & 1990s \\\\",
    ]
    .map(table);
    let mut cases: Vec<(&str, &str)> = rows.iter().map(|t| (t.as_str(), "")).collect();
    cases.push(("\\begin{tabular}{lS} A & {T / \\unit{\\second}} \\\\ a & 2 \\\\ b & 3 \\\\ \\end{tabular}", ""));
    run("quiet-cells", Engine::PdfTeX, "unit-in-cells", &cases);
}
