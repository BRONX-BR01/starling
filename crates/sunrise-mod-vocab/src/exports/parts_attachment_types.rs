//! Typed attachment descriptors, registration records, issued keys, and declaration validation.
pub use crate::parts::{
    AttachmentCodec, AttachmentDescriptor, AttachmentKey, AttachmentSyncCodec, CodecContext,
    ErasedAttachmentDescriptor, RegisteredAttachment,
};
mod __private {
    pub use crate::parts::{
        AttachmentSyncProjectionError, CodecRegistryBackend, attachment_sync_projection,
        check_attachment_descriptor, registered_clone_attachment_policy,
        report_attachment_clone_error, report_attachment_save_error, shared_codec_context,
        validate_attachment_key, validate_attachment_use, validate_declared_attachment,
    };
}
