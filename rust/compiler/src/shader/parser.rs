use super::lexer::{Kind, Token, tokens};
use super::{
    Declaration, Error, Expr, Expression, Id, Item, Location, Parameter, Result, Statement, Stmt, Syntax, entry_kind,
    type_name,
};

pub fn parse(source: &str) -> Result<Syntax<'_>> {
    let mut parser = Parser {
        tokens: tokens(source)?,
        pos: 0,
        depth: 0,
        tree: Syntax { items: vec![], statements: vec![], expressions: vec![] },
    };
    while parser.current().kind != Kind::End {
        if parser.take(";") {
            continue;
        }
        let item = parser.item()?;
        parser.tree.items.push(item);
    }
    Ok(parser.tree)
}

struct Parser<'a> {
    tokens: Vec<Token<'a>>,
    pos: usize,
    depth: u32,
    tree: Syntax<'a>,
}

fn qualifier(name: &str) -> bool {
    matches!(name, "static" | "inline" | "const" | "constexpr" | "constant" | "thread")
}

impl<'a> Parser<'a> {
    fn current(&self) -> Token<'a> {
        self.tokens[self.pos]
    }
    fn next_kind(&self) -> Kind<'a> {
        self.tokens.get(self.pos + 1).map_or(Kind::End, |t| t.kind)
    }

    fn take(&mut self, s: &str) -> bool {
        if self.current().kind != Kind::Symbol(s) {
            return false;
        }
        self.pos += 1;
        true
    }

    fn fail(&self, message: impl Into<String>) -> Error {
        self.current().loc.error(message)
    }

    fn expect(&mut self, s: &str) -> Result<()> {
        if !self.take(s) {
            return Err(self.fail(format!("expected {s}{}", self.describe())));
        }
        Ok(())
    }

    fn describe(&self) -> String {
        match self.current().kind {
            Kind::Symbol(s) | Kind::Ident(s) => format!(" before {s}"),
            Kind::Int(..) | Kind::Float(_) => " before a number".into(),
            Kind::End => " at the end of the shader".into(),
        }
    }

    fn ident(&mut self) -> Result<&'a str> {
        let Kind::Ident(s) = self.current().kind else {
            return Err(self.fail(format!("expected a name{}", self.describe())));
        };
        self.pos += 1;
        Ok(s)
    }

    fn nest(&mut self) -> Result<()> {
        self.depth += 1;
        if self.depth > 96 {
            return Err(self.fail("shader code is nested too deeply"));
        }
        Ok(())
    }

    fn add_expr(&mut self, loc: Location, kind: Expr<'a>) -> Id {
        let id = self.tree.expressions.len();
        self.tree.expressions.push(Expression { kind, loc });
        id
    }

    fn add_stmt(&mut self, loc: Location, kind: Stmt<'a>) -> Id {
        let id = self.tree.statements.len();
        self.tree.statements.push(Statement { kind, loc });
        id
    }

    fn qualifiers(&mut self) -> bool {
        let mut constant = false;
        while let Kind::Ident(name) = self.current().kind
            && qualifier(name)
        {
            constant |= matches!(name, "const" | "constant" | "constexpr");
            self.pos += 1;
        }
        constant
    }

    fn item(&mut self) -> Result<Item<'a>> {
        let Token { kind, loc } = self.current();
        if let Kind::Ident(n) = kind
            && n.starts_with("LOOM_")
            && self.next_kind() == Kind::Symbol("(")
        {
            let kind=entry_kind(n).ok_or_else(||self.fail(format!("unknown entry {n}; use LOOM_FILL, LOOM_COLOR_EFFECT, LOOM_DISTORTION_EFFECT, LOOM_LAYER_EFFECT, LOOM_INSTANCE, LOOM_MATERIAL or LOOM_PLACE")))?;
            self.pos += 2;
            let name = self.ident()?;
            self.expect(")")?;
            return Ok(Item::Entry { kind, name, body: self.block()?, loc });
        }
        let constant = self.qualifiers();
        if !matches!(self.current().kind, Kind::Ident(_)) {
            return Err(self.fail(format!("expected a function, a constant or a LOOM_ entry{}", self.describe())));
        }
        if constant {
            let declaration = self.declaration(true)?;
            self.expect(";")?;
            return Ok(Item::Constant(declaration));
        }
        let returns = self.ident()?;
        let at = self.current().loc;
        let name = self.ident()?;
        if !self.take("(") {
            return Err(at.error("a global value must be declared constant"));
        }
        let mut params = Vec::new();
        if self.current().kind == Kind::Ident("void") && self.next_kind() == Kind::Symbol(")") {
            self.pos += 1;
        }
        if self.current().kind != Kind::Symbol(")") {
            loop {
                self.qualifiers();
                let loc = self.current().loc;
                let ty = self.ident()?;
                let reference = self.take("&");
                if self.current().kind == Kind::Symbol("*") {
                    return Err(self.fail("pointers are not part of Loom shaders"));
                }
                let name = self.ident()?;
                if self.current().kind == Kind::Symbol("[") {
                    return Err(self.fail("array parameters are not part of Loom shaders"));
                }
                params.push(Parameter { ty, reference, name, loc });
                if params.len() > 16 {
                    return Err(self.fail("a function takes at most 16 parameters"));
                }
                if !self.take(",") {
                    break;
                }
            }
        }
        self.expect(")")?;
        Ok(Item::Function { returns, name, params, body: self.block()?, loc })
    }

    fn block(&mut self) -> Result<Vec<Id>> {
        self.expect("{")?;
        self.nest()?;
        let mut body = Vec::new();
        while !self.take("}") {
            if self.current().kind == Kind::End {
                return Err(self.fail("expected } at the end of the shader"));
            }
            body.push(self.statement()?);
        }
        self.depth -= 1;
        Ok(body)
    }

    fn is_declaration(&self) -> bool {
        matches!(self.current().kind,Kind::Ident(n) if qualifier(n) || matches!(self.next_kind(),Kind::Ident(_)))
    }

    fn declaration(&mut self, constant: bool) -> Result<Id> {
        let loc = self.current().loc;
        let constant = self.qualifiers() || constant;
        let at = self.current().loc;
        let ty = self.ident()?;
        if type_name(ty).is_none() && !ty.starts_with("Loom") {
            return Err(at.error(format!("unknown type {ty}")));
        }
        let mut decls = Vec::new();
        loop {
            let loc = self.current().loc;
            let name = self.ident()?;
            let size = if self.take("[") {
                let x = self.expression()?;
                self.expect("]")?;
                Some(x)
            } else {
                None
            };
            let value = if self.take("=") || self.current().kind == Kind::Symbol("{") {
                Some(self.initializer()?)
            } else {
                None
            };
            decls.push(Declaration { name, size, value, loc });
            if !self.take(",") {
                break;
            }
        }
        Ok(self.add_stmt(loc, Stmt::Declare(ty, constant, decls)))
    }

    fn initializer(&mut self) -> Result<Id> {
        let loc = self.current().loc;
        if !self.take("{") {
            return self.expression();
        }
        self.nest()?;
        let mut items = Vec::new();
        while self.current().kind != Kind::Symbol("}") {
            items.push(self.initializer()?);
            if items.len() > loom_shader_program::limits::ARRAY_LENGTH {
                return Err(self.fail("an initializer has at most 256 values"));
            }
            if !self.take(",") {
                break;
            }
        }
        self.expect("}")?;
        self.depth -= 1;
        Ok(self.add_expr(loc, Expr::List(items)))
    }

    fn statement(&mut self) -> Result<Id> {
        let Token { kind, loc } = self.current();
        let statement = match kind {
            Kind::Symbol("{") => Stmt::Block(self.block()?),
            Kind::Symbol(";") => {
                self.pos += 1;
                Stmt::Empty
            }
            Kind::Ident("if") => {
                self.pos += 1;
                self.expect("(")?;
                let condition = self.expression()?;
                self.expect(")")?;
                self.nest()?;
                let yes = self.statement()?;
                let no = if self.current().kind == Kind::Ident("else") {
                    self.pos += 1;
                    Some(self.statement()?)
                } else {
                    None
                };
                self.depth -= 1;
                Stmt::Branch(condition, yes, no)
            }
            Kind::Ident("for") => {
                self.pos += 1;
                self.expect("(")?;
                if !self.is_declaration() {
                    return Err(self.fail("a for loop declares its counter: for (int i = 0; i < 8; i++)"));
                }
                let initial = self.declaration(false)?;
                self.expect(";")?;
                let condition = self.expression()?;
                self.expect(";")?;
                let step = self.simple()?;
                self.expect(")")?;
                self.nest()?;
                let body = self.statement()?;
                self.depth -= 1;
                Stmt::Loop { initial, condition, step, body }
            }
            Kind::Ident("return") => {
                self.pos += 1;
                let value = if self.take(";") {
                    None
                } else {
                    let x = self.expression()?;
                    self.expect(";")?;
                    Some(x)
                };
                Stmt::Return(value)
            }
            Kind::Ident(n @ ("break" | "continue")) => {
                self.pos += 1;
                self.expect(";")?;
                if n == "break" { Stmt::Break } else { Stmt::Continue }
            }
            Kind::Ident(n @ ("while" | "do")) => {
                return Err(self.fail(format!(
                    "{n} loops are not part of Loom shaders; use a for loop with a constant bound and break"
                )));
            }
            Kind::Ident(
                n @ ("switch" | "goto" | "case" | "default" | "struct" | "typedef" | "using" | "template"
                | "discard_fragment" | "asm"),
            ) => return Err(self.fail(format!("{n} is not part of Loom shaders"))),
            _ => {
                let id = if self.is_declaration() { self.declaration(false)? } else { self.simple()? };
                self.expect(";")?;
                return Ok(id);
            }
        };
        Ok(self.add_stmt(loc, statement))
    }

    fn step(&mut self) -> Option<i32> {
        if self.take("++") {
            Some(1)
        } else if self.take("--") {
            Some(-1)
        } else {
            None
        }
    }

    fn simple(&mut self) -> Result<Id> {
        let loc = self.current().loc;
        if let Some(delta) = self.step() {
            let target = self.postfix()?;
            return Ok(self.add_stmt(loc, Stmt::Step(target, delta)));
        }
        let target = self.expression()?;
        if let Some(delta) = self.step() {
            return Ok(self.add_stmt(loc, Stmt::Step(target, delta)));
        }
        let Kind::Symbol(op @ ("=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=")) =
            self.current().kind
        else {
            return Err(
                self.fail("expected an assignment; a shader statement assigns, declares, branches, loops or returns")
            );
        };
        self.pos += 1;
        let value = self.expression()?;
        Ok(self.add_stmt(loc, Stmt::Assign(target, op, value)))
    }

    fn expression(&mut self) -> Result<Id> {
        self.nest()?;
        let mut id = self.binary(0)?;
        if self.take("?") {
            let yes = self.expression()?;
            self.expect(":")?;
            let no = self.expression()?;
            id = self.add_expr(self.tree.expressions[id].loc, Expr::Ternary(id, yes, no));
        }
        self.depth -= 1;
        Ok(id)
    }

    fn binary(&mut self, min: u8) -> Result<Id> {
        let mut left = self.unary()?;
        while let Kind::Symbol(op) = self.current().kind {
            let p = match op {
                "||" => 0,
                "&&" => 1,
                "|" => 2,
                "^" => 3,
                "&" => 4,
                "==" | "!=" => 5,
                "<" | "<=" | ">" | ">=" => 6,
                "<<" | ">>" => 7,
                "+" | "-" => 8,
                "*" | "/" | "%" => 9,
                _ => break,
            };
            if p < min {
                break;
            }
            self.pos += 1;
            let right = self.binary(p + 1)?;
            left = self.add_expr(self.tree.expressions[left].loc, Expr::Binary(op, left, right));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Id> {
        let Token { kind, loc } = self.current();
        match kind {
            Kind::Symbol(op @ ("-" | "!" | "~" | "+")) => {
                self.pos += 1;
                self.nest()?;
                let operand = self.unary()?;
                self.depth -= 1;
                if op == "+" { Ok(operand) } else { Ok(self.add_expr(loc, Expr::Unary(op, operand))) }
            }
            Kind::Symbol("++" | "--") => Err(self.fail("++ and -- are statements in Loom shaders")),
            Kind::Symbol("&" | "*") => Err(self.fail("pointers are not part of Loom shaders")),
            _ => self.postfix(),
        }
    }

    fn arguments(&mut self) -> Result<Vec<Id>> {
        self.expect("(")?;
        let mut args = Vec::new();
        if !self.take(")") {
            loop {
                args.push(self.expression()?);
                if args.len() > 16 {
                    return Err(self.fail("a call takes at most 16 arguments"));
                }
                if !self.take(",") {
                    break;
                }
            }
            self.expect(")")?;
        }
        Ok(args)
    }

    fn postfix(&mut self) -> Result<Id> {
        let mut e = self.primary()?;
        let loc = self.tree.expressions[e].loc;
        let mut step = 0;
        loop {
            let kind = if self.take(".") {
                let name = self.ident()?;
                if self.current().kind == Kind::Symbol("(") {
                    Expr::Method(e, name, self.arguments()?)
                } else {
                    Expr::Member(e, name)
                }
            } else if self.take("[") {
                let index = self.expression()?;
                self.expect("]")?;
                Expr::Index(e, index)
            } else {
                return Ok(e);
            };
            if step >= 16 {
                return Err(self.fail("too many member accesses in one expression"));
            }
            step += 1;
            e = self.add_expr(loc, kind);
        }
    }

    fn primary(&mut self) -> Result<Id> {
        let Token { kind, loc } = self.current();
        let value = match kind {
            Kind::Int(v, u) => {
                self.pos += 1;
                Expr::Int(v, u)
            }
            Kind::Float(v) => {
                self.pos += 1;
                Expr::Float(v)
            }
            Kind::Ident(n) => {
                self.pos += 1;
                if self.current().kind == Kind::Symbol("(") {
                    Expr::Call(n, self.arguments()?)
                } else if matches!(n, "sizeof" | "as_type" | "reinterpret_cast" | "static_cast") {
                    return Err(loc.error(format!("{n} is not part of Loom shaders")));
                } else {
                    Expr::Name(n)
                }
            }
            Kind::Symbol("(") => {
                self.pos += 1;
                let e = self.expression()?;
                self.expect(")")?;
                return Ok(e);
            }
            _ => return Err(self.fail(format!("expected a value{}", self.describe()))),
        };
        Ok(self.add_expr(loc, value))
    }
}
