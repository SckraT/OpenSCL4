/// Implements `From` for error types that wrap a source error along with the
/// source code location that the error occurred.
///
/// # Example
/// ```ignore
/// use std::assert_matches;
///
/// use crate::macros::impl_from_source_error_with_location;
///
/// enum OuterError {
///     InnerError {
///         source: InnerError,
///         location: &'static std::panic::Location<'static>,
///     },
/// }
///
/// struct InnerError;
///
/// impl_from_source_error_with_location!(OuterError::InnerError(InnerError));
///
/// fn fail() -> Result<(), OuterError> {
///     Err(OuterError::from(InnerError))
/// }
///
/// assert_matches!(fail().unwrap_err(), OuterError::InnerError { .. })
/// ```
macro_rules! impl_from_source_error_with_location {
    ($target_error:ident::$target_variant:ident($source_error:ty)) => {
        impl From<$source_error> for $target_error {
            #[track_caller]
            fn from(source: $source_error) -> $target_error {
                $target_error::$target_variant {
                    source,
                    location: Location::caller(),
                }
            }
        }
    };
}
pub(crate) use impl_from_source_error_with_location;
