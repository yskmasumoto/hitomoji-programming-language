use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TypeRef {
    Int,   // i
    Str,   // s
    Float, // f
    Bool,  // b
    Void,  // v
}

impl TypeRef {
    pub fn from_char(c: char) -> Option<Self> {
        match c {
            'i' => Some(Self::Int),
            's' => Some(Self::Str),
            'f' => Some(Self::Float),
            'b' => Some(Self::Bool),
            'v' => Some(Self::Void),
            _ => None,
        }
    }

    pub fn as_char(self) -> char {
        match self {
            Self::Int => 'i',
            Self::Str => 's',
            Self::Float => 'f',
            Self::Bool => 'b',
            Self::Void => 'v',
        }
    }
}

impl fmt::Display for TypeRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_char())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Lt,
    Gt,
    Eq,
}

impl BinOp {
    pub fn is_arithmetic(self) -> bool {
        matches!(self, Self::Add | Self::Sub | Self::Mul | Self::Div)
    }

    pub fn is_comparison(self) -> bool {
        matches!(self, Self::Lt | Self::Gt | Self::Eq)
    }

    /// Pratt パーシング用の左束縛力。値が大きいほど優先順位が高い。
    pub fn binding_power(self) -> u8 {
        match self {
            Self::Lt | Self::Gt | Self::Eq => 1,
            Self::Add | Self::Sub => 2,
            Self::Mul | Self::Div => 3,
        }
    }
}

impl fmt::Display for BinOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::Lt => "<",
            Self::Gt => ">",
            Self::Eq => "==",
        };
        f.write_str(s)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int(i64),
    Float(f64),
    Str(String),
    Ident(String),
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Call {
        name: String,
        args: Vec<Expr>,
    },
    Cast {
        value: Box<Expr>,
        ty: TypeRef,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    VarDecl {
        ty: TypeRef,
        name: String,
        init: Option<Expr>,
    },
    Assign {
        name: String,
        value: Expr,
    },
    Output(Expr),
    Get {
        ty: TypeRef,
        name: String,
    },
    Return(Option<Expr>),
    If {
        cond: Expr,
        then_branch: Vec<Stmt>,
        else_branch: Option<Vec<Stmt>>,
    },
    While {
        cond: Expr,
        body: Vec<Stmt>,
    },
    ExprStmt(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub ty: TypeRef,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: TypeRef,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Program {
    pub functions: Vec<Function>,
    pub statements: Vec<Stmt>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn type_ref_round_trip() {
        for c in ['i', 's', 'f', 'b', 'v'] {
            let t = TypeRef::from_char(c).unwrap();
            assert_eq!(t.as_char(), c);
        }
    }

    #[test]
    fn type_ref_rejects_unknown() {
        assert_eq!(TypeRef::from_char('x'), None);
    }

    #[test]
    fn binop_classification() {
        assert!(BinOp::Add.is_arithmetic());
        assert!(BinOp::Lt.is_comparison());
        assert!(!BinOp::Add.is_comparison());
        assert!(!BinOp::Eq.is_arithmetic());
    }
}
