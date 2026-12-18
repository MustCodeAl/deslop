//! Subcommand argument parsers for `inspect`, `waive`, `deps`/`dsm`, `timings`, `ai`, and `selftest`.

use std::path::PathBuf;

use ai_harness::sync::SyncMode;
use core_runner::selftest::SelftestKeepMode;

use crate::args_mcp::{CliOutput, req_val, unknown_flag};
use crate::args_types::{Command, CrateContextMode};

pub(crate) fn parse_inspect(args: &[String]) -> Result<Command, String> {
    let mut root = PathBuf::from(".");
    let mut receipt = PathBuf::from(".deslop/receipt.json");
    let mut receipt_set = false;
    let mut diff: Option<(PathBuf, PathBuf)> = None;
    let mut output = CliOutput::Human;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cwd" => root = PathBuf::from(req_val(args, &mut i, "--cwd", "inspect")?),
            "--json" => output = CliOutput::Json,
            "--diff" => {
                let Some(base_str) = args.get(i + 1).filter(|s| !s.starts_with('-')) else {
                    return Err("Option `--diff` requires two receipt paths: `--diff <base-receipt.json> <head-receipt.json>`. Run `deslop inspect --help` for examples.".to_string());
                };
                let Some(head_str) = args.get(i + 2).filter(|s| !s.starts_with('-')) else {
                    return Err("Option `--diff` requires two receipt paths: `--diff <base-receipt.json> <head-receipt.json>`. Run `deslop inspect --help` for examples.".to_string());
                };
                i += 2;
                diff = Some((PathBuf::from(base_str), PathBuf::from(head_str)));
            }
            arg if !arg.starts_with('-') && !receipt_set => {
                receipt = PathBuf::from(arg);
                receipt_set = true;
            }
            arg if !arg.starts_with('-') => {
                return Err(format!(
                    "Unexpected positional argument '{arg}'. To compare two receipts, pass `--diff <base-receipt.json> <head-receipt.json>`. Run `deslop inspect --help`."
                ));
            }
            bad => return Err(unknown_flag("inspect", bad)),
        }
        i += 1;
    }
    Ok(Command::Inspect {
        root,
        receipt,
        diff,
        output,
    })
}

pub(crate) fn parse_waive(args: &[String]) -> Result<Command, String> {
    let mut root = PathBuf::from(".");
    let mut rule: Option<String> = None;
    let mut reason: Option<String> = None;
    let mut file: Option<String> = None;
    let mut expires_on: Option<String> = None;
    let mut output = CliOutput::Human;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cwd" => root = PathBuf::from(req_val(args, &mut i, "--cwd", "waive")?),
            "--reason" => reason = Some(req_val(args, &mut i, "--reason", "waive")?.to_string()),
            "--file" => file = Some(req_val(args, &mut i, "--file", "waive")?.to_string()),
            "--expires" => {
                expires_on = Some(req_val(args, &mut i, "--expires", "waive")?.to_string());
            }
            "--json" => output = CliOutput::Json,
            arg if !arg.starts_with('-') && rule.is_none() => rule = Some(arg.to_string()),
            arg if !arg.starts_with('-') => {
                return Err(format!(
                    "Unexpected positional argument '{arg}' (rule ID was already set). Run `deslop waive --help` to see usage."
                ));
            }
            bad => return Err(unknown_flag("waive", bad)),
        }
        i += 1;
    }
    let rule_id = rule.ok_or_else(|| {
        "Missing <RULE_ID>. Usage: `deslop waive <RULE_ID> --reason \"<explanation >= 12 chars>\"`. Run `deslop waive --help` for examples."
            .to_string()
    })?;
    let reason_text = reason.ok_or_else(|| {
        "Missing `--reason`. You must explain the invariant or constraint justifying this waiver (for example: `--reason \"Verified non-empty by parser invariant above\"`)."
            .to_string()
    })?;
    Ok(Command::Waive {
        root,
        rule: rule_id,
        reason: reason_text,
        file,
        expires_on,
        output,
    })
}

pub(crate) fn parse_root_and_output(
    args: &[String],
    cmd: &str,
) -> Result<(PathBuf, CliOutput), String> {
    let mut root = PathBuf::from(".");
    let mut output = CliOutput::Human;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cwd" => root = PathBuf::from(req_val(args, &mut i, "--cwd", cmd)?),
            "--json" => output = CliOutput::Json,
            bad => return Err(unknown_flag(cmd, bad)),
        }
        i += 1;
    }
    Ok((root, output))
}

pub(crate) fn parse_timings(args: &[String]) -> Result<Command, String> {
    let mut root = PathBuf::from(".");
    let mut file: Option<PathBuf> = None;
    let mut output = CliOutput::Human;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cwd" => root = PathBuf::from(req_val(args, &mut i, "--cwd", "timings")?),
            "--file" => file = Some(PathBuf::from(req_val(args, &mut i, "--file", "timings")?)),
            "--json" => output = CliOutput::Json,
            bad => return Err(unknown_flag("timings", bad)),
        }
        i += 1;
    }
    Ok(Command::Timings { root, file, output })
}

pub(crate) fn parse_ai(args: &[String]) -> Result<Command, String> {
    let Some(sub) = args.first().map(String::as_str) else {
        return Err(
            "Missing `ai` subcommand. Expected `deslop ai sync`, `deslop ai review-copy`, or `deslop ai crate-context`. Run `deslop ai --help` for usage."
                .to_string(),
        );
    };
    let rest = &args[1..];
    match sub {
        "sync" => {
            let mut out = PathBuf::from(".");
            let mut mode = SyncMode::Write;
            let mut output = CliOutput::Human;
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--out" | "--cwd" => {
                        let flag = rest[i].as_str();
                        out = PathBuf::from(req_val(rest, &mut i, flag, "ai")?);
                    }
                    "--check" => mode = SyncMode::Check,
                    "--json" => output = CliOutput::Json,
                    bad => return Err(unknown_flag("ai", bad)),
                }
                i += 1;
            }
            Ok(Command::AiSync { out, mode, output })
        }
        "review-copy" => {
            let mut output = CliOutput::Human;
            for arg in rest {
                match arg.as_str() {
                    "--json" => output = CliOutput::Json,
                    bad => return Err(unknown_flag("ai", bad)),
                }
            }
            Ok(Command::AiReviewCopy { output })
        }
        "crate-context" => parse_ai_crate_context(rest),
        other => Err(format!(
            "Unknown `ai` subcommand '{other}'. Expected `sync`, `review-copy`, or `crate-context`. Run `deslop ai --help`."
        )),
    }
}

pub(crate) fn parse_selftest(args: &[String]) -> Result<Command, String> {
    let mut keep = SelftestKeepMode::Cleanup;
    let mut output = CliOutput::Human;
    for arg in args {
        match arg.as_str() {
            "--keep" => keep = SelftestKeepMode::Keep,
            "--json" => output = CliOutput::Json,
            bad => return Err(unknown_flag("selftest", bad)),
        }
    }
    Ok(Command::Selftest { keep, output })
}

fn parse_ai_crate_context(rest: &[String]) -> Result<Command, String> {
    let mut root = PathBuf::from(".");
    let mut crate_name: Option<String> = None;
    let mut mode = CrateContextMode::PrintOnly;
    let mut output = CliOutput::Human;
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--cwd" => root = PathBuf::from(req_val(rest, &mut i, "--cwd", "ai")?),
            "--crate" => crate_name = Some(req_val(rest, &mut i, "--crate", "ai")?.to_string()),
            "--write" => mode = CrateContextMode::WriteFile,
            "--json" => output = CliOutput::Json,
            bad => return Err(unknown_flag("ai", bad)),
        }
        i += 1;
    }
    Ok(Command::AiCrateContext {
        root,
        crate_name,
        mode,
        output,
    })
}
