use std::{
    any::Any,
    fmt::{self, Debug},
    io::{self, Cursor},
};

use azalea_buf::{AzBuf, BufReadError};
use azalea_core::codec_utils::is_default;
use azalea_registry::builtin::{DataComponentKind, DataComponentPredicateKind};
use serde::{Serialize, Serializer, ser::SerializeMap};
use simdnbt::owned::NbtTag;

use super::{DataComponentTrait, DataComponentUnion, EncodableDataComponent};

/// The components that a block entity or an item must have.
#[derive(AzBuf, Clone, Debug, Default, PartialEq, Serialize)]
pub struct DataComponentMatchers {
    #[serde(rename = "components", skip_serializing_if = "is_default")]
    pub exact: DataComponentExactPredicate,
    #[serde(
        rename = "predicates",
        serialize_with = "serialize_partial",
        skip_serializing_if = "is_default"
    )]
    pub partial: Vec<PartialDataComponentPredicate>,
}

/// A condition on one component, with its value as the server encoded it.
#[derive(AzBuf, Clone, Debug, PartialEq)]
pub struct PartialDataComponentPredicate {
    pub kind: PartialDataComponentPredicateKind,
    pub value: NbtTag,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PartialDataComponentPredicateKind {
    Predicate(DataComponentPredicateKind),
    /// The component must be present, with any value.
    AnyValue(DataComponentKind),
}
impl AzBuf for PartialDataComponentPredicateKind {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        Ok(if bool::azalea_read(buf)? {
            Self::Predicate(AzBuf::azalea_read(buf)?)
        } else {
            Self::AnyValue(AzBuf::azalea_read(buf)?)
        })
    }
    fn azalea_write(&self, buf: &mut impl io::Write) -> io::Result<()> {
        match self {
            Self::Predicate(kind) => {
                true.azalea_write(buf)?;
                kind.azalea_write(buf)
            }
            Self::AnyValue(kind) => {
                false.azalea_write(buf)?;
                kind.azalea_write(buf)
            }
        }
    }
}

fn serialize_partial<S: Serializer>(
    predicates: &[PartialDataComponentPredicate],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(predicates.len()))?;
    for predicate in predicates {
        let kind = match predicate.kind {
            PartialDataComponentPredicateKind::Predicate(kind) => kind.to_string(),
            PartialDataComponentPredicateKind::AnyValue(kind) => kind.to_string(),
        };
        map.serialize_entry(&kind, &predicate.value)?;
    }
    map.end()
}

/// Similar to [`DataComponentPatch`](crate::DataComponentPatch), but it's only
/// additive, meaning that there are no `None` values.
///
/// If you got this from an `ItemCost`, consider using
/// `ItemCost::into_item_stack` for a better API instead.
#[derive(AzBuf, Clone, Debug, Default, PartialEq)]
pub struct DataComponentExactPredicate {
    pub expected: Vec<TypedDataComponent>,
}

/// A data component along with its kind.
pub struct TypedDataComponent {
    kind: DataComponentKind,
    value: DataComponentUnion,
}
impl TypedDataComponent {
    pub fn kind(&self) -> &DataComponentKind {
        &self.kind
    }
    pub fn value(&self) -> &DataComponentUnion {
        &self.value
    }
    pub fn as_dyn(&self) -> &dyn EncodableDataComponent {
        // SAFETY: the kind is correct because we got it from azalea_read_as,
        // and the kind isn't mutable
        unsafe { self.value.as_kind(self.kind) }
    }
    pub fn get<T: DataComponentTrait>(&self) -> Option<&T> {
        let component = self.as_dyn();
        let component_any = component as &dyn Any;
        component_any.downcast_ref::<T>()
    }
}
impl AzBuf for TypedDataComponent {
    fn azalea_read(buf: &mut Cursor<&[u8]>) -> Result<Self, BufReadError> {
        let kind = DataComponentKind::azalea_read(buf)?;
        let value = DataComponentUnion::azalea_read_as(kind, buf)?;
        Ok(Self { kind, value })
    }
    fn azalea_write(&self, buf: &mut impl io::Write) -> io::Result<()> {
        self.kind.azalea_write(buf)?;
        unsafe { self.value.azalea_write_as(self.kind, buf) }
    }
}
impl Debug for TypedDataComponent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TypedDataComponent")
            .field("kind", &self.kind)
            .finish()
    }
}
impl Clone for TypedDataComponent {
    fn clone(&self) -> Self {
        Self {
            kind: self.kind,
            value: unsafe { self.value.clone_as(self.kind) },
        }
    }
}
impl Drop for TypedDataComponent {
    fn drop(&mut self) {
        unsafe { self.value.drop_as(self.kind) };
    }
}
impl PartialEq for TypedDataComponent {
    fn eq(&self, other: &Self) -> bool {
        if self.kind != other.kind {
            return false;
        }
        self.as_dyn().eq(other.as_dyn())
    }
}
impl Serialize for DataComponentExactPredicate {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.expected.len()))?;
        for component in &self.expected {
            // SAFETY: the kind is correct because we got it from
            // azalea_read_as, and the kind isn't mutable
            unsafe { component.value.serialize_entry_as(&mut map, component.kind) }?;
        }
        map.end()
    }
}
