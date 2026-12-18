//! AST-backed Go D0 rule scanner built on `tree-sitter-go` with transparent lexical fallback.

mod helpers;

use std::collections::BTreeSet;

use core_contract::types::Finding;
use core_scanner::walker::ScannedFile;
use tree_sitter::{Node, Parser};

use self::helpers::{
    assigned_to_struct_field, composite_literal_has_field, detect_main_package,
    is_errorf_unwrapped_err, is_unbounded_http_body_arg, node_text, params_look_like_http_handler,
    return_mentions_ident, returned_directly, short_decl_var_name, subtree_has_sql_concat,
};
use crate::rules_catalog::build_go_finding;

/// Attempts `tree-sitter-go` AST evaluation on `raw`, returning `None` when parsing fails
/// or reports syntax errors so `scan_source` falls back cleanly to lexical checks.
pub(crate) fn scan_go_ast(
    file: &ScannedFile,
    raw: &str,
    raw_lines: &[&str],
) -> Option<Vec<Finding>> {
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_go::LANGUAGE.into()).ok()?;
    let tree = parser.parse(raw, None)?;
    let root = tree.root_node();
    if root.has_error() {
        return None;
    }

    let is_main_pkg = detect_main_package(root, raw.as_bytes());
    let mut visitor = GoAstVisitor {
        file,
        bytes: raw.as_bytes(),
        raw_lines,
        pkg_kind: if is_main_pkg {
            PackageKind::Main
        } else {
            PackageKind::Library
        },
        handler_scope: HandlerScope::Outside,
        for_loop_depth: 0,
        pipe_stack: Vec::new(),
        ticker_stack: Vec::new(),
        emitted: BTreeSet::new(),
        findings: Vec::new(),
    };
    visitor.visit_node(root);
    visitor
        .findings
        .sort_by_key(|f| (f.line, f.rule_id.clone()));
    Some(visitor.findings)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PackageKind {
    Main,
    Library,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HandlerScope {
    Outside,
    InHttpHandler,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum FlagState {
    #[default]
    No,
    Yes,
}

#[derive(Default)]
struct PipeState {
    pipe_line: Option<usize>,
    started: FlagState,
    consumed: FlagState,
}

#[derive(Default)]
struct TickerState {
    ticker_line: Option<usize>,
    ticker_var: Option<String>,
    stopped: FlagState,
    returned: FlagState,
}

struct GoAstVisitor<'src> {
    file: &'src ScannedFile,
    bytes: &'src [u8],
    raw_lines: &'src [&'src str],
    pkg_kind: PackageKind,
    handler_scope: HandlerScope,
    for_loop_depth: usize,
    pipe_stack: Vec<PipeState>,
    ticker_stack: Vec<TickerState>,
    emitted: BTreeSet<(&'static str, usize)>,
    findings: Vec<Finding>,
}

impl GoAstVisitor<'_> {
    fn emit(&mut self, rule_id: &'static str, node: Node<'_>) {
        let line_no = node.start_position().row + 1;
        self.emit_at_line(rule_id, line_no);
    }

    fn emit_at_line(&mut self, rule_id: &'static str, line_no: usize) {
        if self.emitted.insert((rule_id, line_no)) {
            let snip = self
                .raw_lines
                .get(line_no.saturating_sub(1))
                .copied()
                .unwrap_or("")
                .trim();
            self.findings.push(build_go_finding(
                rule_id,
                &self.file.rel_path,
                line_no,
                snip,
            ));
        }
    }

    fn visit_node(&mut self, node: Node<'_>) {
        match node.kind() {
            "function_declaration" | "method_declaration" => {
                let prev_handler = self.handler_scope;
                let prev_loop = self.for_loop_depth;
                self.handler_scope = if params_look_like_http_handler(node, self.bytes) {
                    HandlerScope::InHttpHandler
                } else {
                    HandlerScope::Outside
                };
                self.for_loop_depth = 0;
                self.pipe_stack.push(PipeState::default());
                self.ticker_stack.push(TickerState::default());
                self.visit_children(node);
                if let Some(state) = self.pipe_stack.pop() {
                    self.flush_pipe_state(state);
                }
                if let Some(tstate) = self.ticker_stack.pop() {
                    self.flush_ticker_state(tstate);
                }
                self.for_loop_depth = prev_loop;
                self.handler_scope = prev_handler;
                return;
            }
            "func_literal" => {
                let prev_handler = self.handler_scope;
                let prev_loop = self.for_loop_depth;
                if params_look_like_http_handler(node, self.bytes) {
                    self.handler_scope = HandlerScope::InHttpHandler;
                }
                self.for_loop_depth = 0;
                self.pipe_stack.push(PipeState::default());
                self.ticker_stack.push(TickerState::default());
                self.visit_children(node);
                if let Some(state) = self.pipe_stack.pop() {
                    self.flush_pipe_state(state);
                }
                if let Some(tstate) = self.ticker_stack.pop() {
                    self.flush_ticker_state(tstate);
                }
                self.for_loop_depth = prev_loop;
                self.handler_scope = prev_handler;
                return;
            }
            "return_statement" => {
                if let Some(tstate) = self.ticker_stack.last_mut()
                    && let Some(ref var) = tstate.ticker_var
                    && return_mentions_ident(node, self.bytes, var)
                {
                    tstate.returned = FlagState::Yes;
                }
            }
            "for_statement" => {
                self.for_loop_depth += 1;
                self.visit_children(node);
                self.for_loop_depth -= 1;
                return;
            }
            "defer_statement" => {
                if self.for_loop_depth > 0 {
                    self.emit("GO_DEFER_IN_LOOP", node);
                }
            }
            "assignment_statement" => {
                self.check_assignment(node);
            }
            "selector_expression" => {
                if node_text(node, self.bytes) == "http.DefaultClient" {
                    self.emit("GO_HTTP_DEFAULT_CLIENT", node);
                }
            }
            "call_expression" => {
                self.check_call(node);
            }
            "composite_literal" => {
                self.check_composite_literal(node);
            }
            _ => {}
        }
        self.visit_children(node);
    }

    fn visit_children(&mut self, node: Node<'_>) {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            self.visit_node(child);
        }
    }

    fn flush_pipe_state(&mut self, state: PipeState) {
        if let Some(line_no) = state.pipe_line
            && state.started == FlagState::Yes
            && state.consumed == FlagState::No
        {
            self.emit_at_line("GO_UNREAD_CMD_PIPE", line_no);
        }
    }

    fn flush_ticker_state(&mut self, state: TickerState) {
        if let Some(line_no) = state.ticker_line
            && state.stopped == FlagState::No
            && state.returned == FlagState::No
        {
            self.emit_at_line("GO_TICKER_NO_STOP", line_no);
        }
    }

    fn check_assignment(&mut self, node: Node<'_>) {
        let Some(op) = node.child_by_field_name("operator") else {
            return;
        };
        if node_text(op, self.bytes) != "=" {
            return;
        }
        let Some(left) = node.child_by_field_name("left") else {
            return;
        };
        let mut cursor = left.walk();
        let mut count = 0usize;
        let mut all_blank = true;
        for lhs_item in left.named_children(&mut cursor) {
            count += 1;
            if lhs_item.kind() != "identifier" || node_text(lhs_item, self.bytes) != "_" {
                all_blank = false;
                break;
            }
        }
        if count > 0 && all_blank {
            self.emit("GO_IGNORED_ERROR", node);
        }
    }

    fn check_call(&mut self, node: Node<'_>) {
        let Some(func) = node.child_by_field_name("function") else {
            return;
        };
        let func_text = node_text(func, self.bytes);

        if func.kind() == "identifier" {
            if self.pkg_kind == PackageKind::Library && func_text == "panic" {
                self.emit("GO_PROD_PANIC", node);
            } else if func_text == "recover"
                && node
                    .parent()
                    .is_some_and(|p| p.kind() == "expression_statement")
            {
                self.emit("GO_SILENT_RECOVER", node);
            }
        }

        if self.handler_scope == HandlerScope::InHttpHandler && func_text == "context.Background" {
            self.emit("GO_BG_CONTEXT_IN_HANDLER", node);
        }

        if matches!(func_text, "http.Get" | "http.Post" | "http.Head") {
            self.emit("GO_HTTP_DEFAULT_CLIENT", node);
        }

        if func_text == "exec.Command" {
            self.emit("GO_UNBOUNDED_EXEC_COMMAND", node);
        }

        if self.for_loop_depth > 0 && func_text == "time.After" {
            self.emit("GO_TIME_AFTER_IN_LOOP", node);
        }

        if self.pkg_kind == PackageKind::Library
            && matches!(
                func_text,
                "os.Exit" | "log.Fatal" | "log.Fatalf" | "log.Fatalln"
            )
        {
            self.emit("GO_OS_EXIT_IN_LIB", node);
        }

        if func_text == "fmt.Errorf"
            && node
                .child_by_field_name("arguments")
                .is_some_and(|args| is_errorf_unwrapped_err(args, self.bytes))
        {
            self.emit("GO_ERRORF_NO_WRAP", node);
        }

        if func_text == "io.ReadAll"
            && node
                .child_by_field_name("arguments")
                .is_some_and(|args| is_unbounded_http_body_arg(args, self.bytes))
        {
            self.emit("GO_UNBOUNDED_HTTP_READ", node);
        }

        let field_name = if func.kind() == "selector_expression" {
            func.child_by_field_name("field")
                .map(|f| node_text(f, self.bytes))
        } else {
            None
        };

        if let Some(field) = field_name
            && matches!(
                field,
                "Query" | "QueryRow" | "Exec" | "QueryContext" | "QueryRowContext" | "ExecContext"
            )
            && node
                .child_by_field_name("arguments")
                .is_some_and(|args| subtree_has_sql_concat(args, self.bytes))
        {
            self.emit("GO_SQL_STRING_CONCAT", node);
        }

        let call_line = node.start_position().row + 1;
        if let Some(state) = self.pipe_stack.last_mut() {
            if matches!(field_name, Some("StdoutPipe" | "StderrPipe")) && state.pipe_line.is_none()
            {
                state.pipe_line = Some(call_line);
            }
            if field_name == Some("Start") {
                state.started = FlagState::Yes;
            }
            if matches!(func_text, "io.ReadAll" | "io.Copy" | "bufio.NewScanner")
                || matches!(field_name, Some("Read" | "Output" | "CombinedOutput"))
            {
                state.consumed = FlagState::Yes;
            }
        }
        if let Some(tstate) = self.ticker_stack.last_mut() {
            if func_text == "time.NewTicker"
                && tstate.ticker_line.is_none()
                && !assigned_to_struct_field(node)
                && !returned_directly(node)
            {
                tstate.ticker_line = Some(call_line);
                tstate.ticker_var = short_decl_var_name(node, self.bytes);
            }
            if field_name == Some("Stop") {
                tstate.stopped = FlagState::Yes;
            }
        }
    }

    fn check_composite_literal(&mut self, node: Node<'_>) {
        let Some(ty) = node.child_by_field_name("type") else {
            return;
        };
        if node_text(ty, self.bytes) != "http.Client" {
            return;
        }
        let Some(body) = node.child_by_field_name("body") else {
            self.emit("GO_HTTP_CLIENT_NO_TIMEOUT", node);
            return;
        };
        if !composite_literal_has_field(body, self.bytes, "Timeout") {
            self.emit("GO_HTTP_CLIENT_NO_TIMEOUT", node);
        }
    }
}

#[cfg(test)]
mod tests;
