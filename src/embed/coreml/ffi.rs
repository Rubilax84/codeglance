//! One of the crate's two unsafe modules (the other is `grammar::load`):
//! Core ML through objc2. Every call
//! runs in its own autorelease pool, so indexing thousands of chunks does
//! not pile up Objective-C objects, and every NSError becomes an error.

#![allow(unsafe_code)]

use anyhow::{Context, Result, anyhow, bail};
use block2::StackBlock;
use half::f16;
use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2_core_ml::{
    MLComputeUnits, MLDictionaryFeatureProvider, MLFeatureProvider, MLFeatureValue, MLModel,
    MLModelConfiguration, MLMultiArray, MLMultiArrayDataType,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSInteger, NSNumber, NSString, NSURL};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::fs;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

const COMPILED_EXTENSION: &str = "mlmodelc";
/// Rewritten whenever `convert.py` saves the package again.
const MANIFEST: &str = "Manifest.json";
const INPUT_IDS: &str = "input_ids";
const ATTENTION_MASK: &str = "attention_mask";
const OUTPUT: &str = "embedding";

/// `package` compiled for this machine, kept beside it as `.mlmodelc` and
/// compiled again when the package is newer. When it cannot be moved
/// there, Core ML's temporary copy serves this run.
pub fn compiled(package: &Path) -> Result<PathBuf> {
    let target = package.with_extension(COMPILED_EXTENSION);
    if fresh(&target, &package.join(MANIFEST)) {
        return Ok(target);
    }
    let made = autoreleasepool(|_| -> Result<PathBuf> {
        let url = NSURL::from_directory_path(package)
            .with_context(|| format!("`{}` is not a usable path", package.display()))?;
        // The asynchronous variant would need a run loop this process does not have.
        #[allow(deprecated)]
        let made = unsafe { MLModel::compileModelAtURL_error(&url) }.map_err(core_ml)?;
        made.to_file_path()
            .context("Core ML compiled the model to a non-file URL")
    })?;
    if target.exists() {
        let _ = fs::remove_dir_all(&target);
    }
    Ok(match fs::rename(&made, &target) {
        Ok(()) => target,
        Err(_) => made,
    })
}

fn fresh(compiled: &Path, manifest: &Path) -> bool {
    let modified = |path: &Path| fs::metadata(path).and_then(|meta| meta.modified()).ok();
    match (modified(compiled), modified(manifest)) {
        (Some(compiled), Some(manifest)) => compiled >= manifest,
        (Some(_), None) => true,
        _ => false,
    }
}

/// One function of a compiled model, loaded for the CPU and Neural Engine.
pub struct Function {
    model: Retained<MLModel>,
}

// SAFETY: an MLModel is not tied to the thread that loaded it, and the
// embedder's mutex keeps every use of it to one thread at a time.
unsafe impl Send for Function {}

impl Function {
    pub fn load(compiled: &Path, name: &str) -> Result<Function> {
        autoreleasepool(|_| {
            let url = NSURL::from_directory_path(compiled)
                .with_context(|| format!("`{}` is not a usable path", compiled.display()))?;
            let model = unsafe {
                let config = MLModelConfiguration::new();
                config.setComputeUnits(MLComputeUnits::CPUAndNeuralEngine);
                config.setFunctionName(Some(&NSString::from_str(name)));
                MLModel::modelWithContentsOfURL_configuration_error(&url, &config)
            }
            .map_err(core_ml)
            .with_context(|| format!("loading model function `{name}`"))?;
            Ok(Function { model })
        })
    }

    /// The `dims`-long output for one padded input.
    pub fn predict(
        &self,
        input_ids: &[i32],
        attention_mask: &[i32],
        dims: usize,
    ) -> Result<Vec<f32>> {
        autoreleasepool(|_| {
            let ids = int_array(input_ids)?;
            let mask = int_array(attention_mask)?;
            let (ids, mask) = unsafe {
                (
                    MLFeatureValue::featureValueWithMultiArray(&ids),
                    MLFeatureValue::featureValueWithMultiArray(&mask),
                )
            };
            let (ids_key, mask_key) = (
                NSString::from_str(INPUT_IDS),
                NSString::from_str(ATTENTION_MASK),
            );
            let (ids, mask): (&AnyObject, &AnyObject) = (&ids, &mask);
            let features: Retained<NSDictionary<NSString, AnyObject>> =
                NSDictionary::from_slices(&[&*ids_key, &*mask_key], &[ids, mask]);
            let output = unsafe {
                let input = MLDictionaryFeatureProvider::initWithDictionary_error(
                    MLDictionaryFeatureProvider::alloc(),
                    &features,
                )
                .map_err(core_ml)?;
                self.model
                    .predictionFromFeatures_error(ProtocolObject::from_ref(&*input))
                    .map_err(core_ml)?
            };
            let value = unsafe { output.featureValueForName(&NSString::from_str(OUTPUT)) }
                .with_context(|| format!("the model has no `{OUTPUT}` output"))?;
            let array = unsafe { value.multiArrayValue() }
                .with_context(|| format!("`{OUTPUT}` is not an array"))?;
            floats(&array, dims)
        })
    }
}

/// A `(1, N)` Int32 array holding `values`.
fn int_array(values: &[i32]) -> Result<Retained<MLMultiArray>> {
    let length = NSInteger::try_from(values.len())?;
    let shape = NSArray::from_retained_slice(&[
        NSNumber::numberWithInteger(1),
        NSNumber::numberWithInteger(length),
    ]);
    let array = unsafe {
        MLMultiArray::initWithShape_dataType_error(
            MLMultiArray::alloc(),
            &shape,
            MLMultiArrayDataType::Int32,
        )
    }
    .map_err(core_ml)?;
    let written = Cell::new(false);
    let fill = StackBlock::new(
        |bytes: NonNull<c_void>, size: NSInteger, _strides: NonNull<NSArray<NSNumber>>| {
            if usize::try_from(size).is_ok_and(|size| size >= size_of_val(values)) {
                // SAFETY: Core ML hands the array's own buffer of `size`
                // bytes; made without strides, a (1, N) array is contiguous.
                let target = unsafe {
                    std::slice::from_raw_parts_mut(bytes.as_ptr().cast::<i32>(), values.len())
                };
                target.copy_from_slice(values);
                written.set(true);
            }
        },
    );
    unsafe { array.getMutableBytesWithHandler(&fill) };
    if !written.get() {
        bail!("Core ML gave an input buffer smaller than the input");
    }
    Ok(array)
}

/// The `dims` values of a `(1, dims)` output, Float32 or Float16.
fn floats(array: &MLMultiArray, dims: usize) -> Result<Vec<f32>> {
    let (count, data_type, strides) = unsafe { (array.count(), array.dataType(), array.strides()) };
    let last_stride = strides.lastObject().map(|stride| stride.integerValue());
    if usize::try_from(count).ok() != Some(dims) || last_stride != Some(1) {
        bail!("the model returned {count} values, not {dims} in a row");
    }
    let out = RefCell::new(Vec::with_capacity(dims));
    let read = StackBlock::new(|bytes: NonNull<c_void>, size: NSInteger| {
        let size = usize::try_from(size).unwrap_or_default();
        let mut out = out.borrow_mut();
        // SAFETY: the buffer holds `size` bytes of `data_type` values; only
        // `dims` of them are read after checking that they fit.
        if data_type == MLMultiArrayDataType::Float32 && size >= dims * size_of::<f32>() {
            let values = unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast::<f32>(), dims) };
            out.extend_from_slice(values);
        } else if data_type == MLMultiArrayDataType::Float16 && size >= dims * size_of::<u16>() {
            let values = unsafe { std::slice::from_raw_parts(bytes.as_ptr().cast::<u16>(), dims) };
            out.extend(values.iter().map(|&bits| f16::from_bits(bits).to_f32()));
        }
    });
    unsafe { array.getBytesWithHandler(&read) };
    let out = out.into_inner();
    if out.len() != dims {
        bail!("the model returned an embedding of an unexpected type");
    }
    Ok(out)
}

fn core_ml(error: Retained<NSError>) -> anyhow::Error {
    anyhow!("Core ML: {}", error.localizedDescription())
}
