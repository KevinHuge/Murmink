//! Safe RAII FFI wrapper around Apple's `mlx-c` (0.8.0+) C API for Apple Silicon GPU inference.

#![allow(dead_code)]

use anyhow::{anyhow, ensure, Result};
use std::{
    collections::HashMap,
    ffi::{c_char, c_int, c_void, CStr, CString},
    path::Path,
    ptr,
    sync::Mutex,
};

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxArray {
    pub ctx: *mut c_void,
}

impl MlxArray {
    pub const EMPTY: Self = Self {
        ctx: ptr::null_mut(),
    };
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxStream {
    pub ctx: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxDevice {
    pub ctx: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxVectorArray {
    pub ctx: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxMapStringToArray {
    pub ctx: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxMapStringToArrayIter {
    pub ctx: *mut c_void,
    pub map_ctx: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxMapStringToString {
    pub ctx: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MlxDtype {
    Bool = 0,
    Uint8 = 1,
    Uint16 = 2,
    Uint32 = 3,
    Uint64 = 4,
    Int8 = 5,
    Int16 = 6,
    Int32 = 7,
    Int64 = 8,
    Float16 = 9,
    Float32 = 10,
    Float64 = 11,
    Bfloat16 = 12,
    Complex64 = 13,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub enum MlxDeviceType {
    Cpu = 0,
    Gpu = 1,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxOptionalInt {
    pub value: c_int,
    pub has_value: bool,
}

impl MlxOptionalInt {
    pub const NONE: Self = Self {
        value: 0,
        has_value: false,
    };
    pub const fn some(value: i32) -> Self {
        Self {
            value,
            has_value: true,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxOptionalFloat {
    pub value: f32,
    pub has_value: bool,
}

impl MlxOptionalFloat {
    pub const fn some(value: f32) -> Self {
        Self {
            value,
            has_value: true,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MlxOptionalDtype {
    pub value: MlxDtype,
    pub has_value: bool,
}

impl MlxOptionalDtype {
    pub const NONE: Self = Self {
        value: MlxDtype::Float32,
        has_value: false,
    };
    pub const fn some(value: MlxDtype) -> Self {
        Self {
            value,
            has_value: true,
        }
    }
}

type MlxErrorHandler = extern "C" fn(msg: *const c_char, data: *mut c_void);

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

extern "C" fn error_handler(msg: *const c_char, _data: *mut c_void) {
    if !msg.is_null() {
        let s = unsafe { CStr::from_ptr(msg) }
            .to_string_lossy()
            .into_owned();
        if let Ok(mut guard) = LAST_ERROR.lock() {
            *guard = s;
        }
    }
}

fn take_last_error(op: &str, code: c_int) -> anyhow::Error {
    let msg = LAST_ERROR
        .lock()
        .map(|mut g| std::mem::take(&mut *g))
        .unwrap_or_default();
    if msg.is_empty() {
        anyhow!("MLX {op} failed (code {code})")
    } else {
        anyhow!("MLX {op} failed: {msg}")
    }
}

fn check(op: &str, code: c_int) -> Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(take_last_error(op, code))
    }
}

extern "C" {
    fn mlx_set_error_handler(
        handler: MlxErrorHandler,
        data: *mut c_void,
        dtor: Option<extern "C" fn(*mut c_void)>,
    );

    fn mlx_device_new_type(dtype: MlxDeviceType, index: c_int) -> MlxDevice;
    fn mlx_device_free(dev: MlxDevice) -> c_int;
    fn mlx_set_default_device(dev: MlxDevice) -> c_int;
    fn mlx_default_cpu_stream_new() -> MlxStream;
    fn mlx_default_gpu_stream_new() -> MlxStream;
    fn mlx_stream_free(s: MlxStream) -> c_int;
    fn mlx_synchronize(s: MlxStream) -> c_int;

    fn mlx_clear_cache() -> c_int;
    fn mlx_set_cache_limit(res: *mut usize, limit: usize) -> c_int;

    fn mlx_array_new() -> MlxArray;
    fn mlx_array_free(arr: MlxArray) -> c_int;
    fn mlx_array_set(arr: *mut MlxArray, src: MlxArray) -> c_int;
    fn mlx_array_new_float32(val: f32) -> MlxArray;
    fn mlx_array_new_data(
        data: *const c_void,
        shape: *const c_int,
        dim: c_int,
        dtype: MlxDtype,
    ) -> MlxArray;
    fn mlx_array_ndim(arr: MlxArray) -> usize;
    fn mlx_array_shape(arr: MlxArray) -> *const c_int;
    fn mlx_array_dtype(arr: MlxArray) -> MlxDtype;
    fn mlx_array_eval(arr: MlxArray) -> c_int;
    fn mlx_array_item_uint32(res: *mut u32, arr: MlxArray) -> c_int;
    fn mlx_array_item_int32(res: *mut i32, arr: MlxArray) -> c_int;

    fn mlx_vector_array_new_data(data: *const MlxArray, size: usize) -> MlxVectorArray;
    fn mlx_vector_array_free(vec: MlxVectorArray) -> c_int;

    fn mlx_map_string_to_array_new() -> MlxMapStringToArray;
    fn mlx_map_string_to_array_free(map: MlxMapStringToArray) -> c_int;
    fn mlx_map_string_to_array_iterator_new(map: MlxMapStringToArray) -> MlxMapStringToArrayIter;
    fn mlx_map_string_to_array_iterator_free(it: MlxMapStringToArrayIter) -> c_int;
    fn mlx_map_string_to_array_iterator_next(
        key: *mut *const c_char,
        value: *mut MlxArray,
        it: MlxMapStringToArrayIter,
    ) -> c_int;

    fn mlx_map_string_to_string_new() -> MlxMapStringToString;
    fn mlx_map_string_to_string_free(map: MlxMapStringToString) -> c_int;

    fn mlx_load_safetensors(
        res_0: *mut MlxMapStringToArray,
        res_1: *mut MlxMapStringToString,
        file: *const c_char,
        s: MlxStream,
    ) -> c_int;

    fn mlx_add(res: *mut MlxArray, a: MlxArray, b: MlxArray, s: MlxStream) -> c_int;
    fn mlx_multiply(res: *mut MlxArray, a: MlxArray, b: MlxArray, s: MlxStream) -> c_int;
    fn mlx_matmul(res: *mut MlxArray, a: MlxArray, b: MlxArray, s: MlxStream) -> c_int;
    fn mlx_erf(res: *mut MlxArray, a: MlxArray, s: MlxStream) -> c_int;
    fn mlx_sigmoid(res: *mut MlxArray, a: MlxArray, s: MlxStream) -> c_int;
    fn mlx_astype(res: *mut MlxArray, a: MlxArray, dtype: MlxDtype, s: MlxStream) -> c_int;
    fn mlx_reshape(
        res: *mut MlxArray,
        a: MlxArray,
        shape: *const c_int,
        shape_num: usize,
        s: MlxStream,
    ) -> c_int;
    fn mlx_transpose_axes(
        res: *mut MlxArray,
        a: MlxArray,
        axes: *const c_int,
        axes_num: usize,
        s: MlxStream,
    ) -> c_int;
    fn mlx_swapaxes(
        res: *mut MlxArray,
        a: MlxArray,
        axis1: c_int,
        axis2: c_int,
        s: MlxStream,
    ) -> c_int;
    fn mlx_concatenate_axis(
        res: *mut MlxArray,
        arrays: MlxVectorArray,
        axis: c_int,
        s: MlxStream,
    ) -> c_int;
    fn mlx_slice(
        res: *mut MlxArray,
        a: MlxArray,
        start: *const c_int,
        start_num: usize,
        stop: *const c_int,
        stop_num: usize,
        strides: *const c_int,
        strides_num: usize,
        s: MlxStream,
    ) -> c_int;
    fn mlx_take_axis(
        res: *mut MlxArray,
        a: MlxArray,
        indices: MlxArray,
        axis: c_int,
        s: MlxStream,
    ) -> c_int;
    fn mlx_argmax_axis(
        res: *mut MlxArray,
        a: MlxArray,
        axis: c_int,
        keepdims: bool,
        s: MlxStream,
    ) -> c_int;
    fn mlx_expand_dims_axes(
        res: *mut MlxArray,
        a: MlxArray,
        axes: *const c_int,
        axes_num: usize,
        s: MlxStream,
    ) -> c_int;
    fn mlx_squeeze_axis(res: *mut MlxArray, a: MlxArray, axis: c_int, s: MlxStream) -> c_int;
    fn mlx_conv2d(
        res: *mut MlxArray,
        input: MlxArray,
        weight: MlxArray,
        stride_0: c_int,
        stride_1: c_int,
        padding_0: c_int,
        padding_1: c_int,
        dilation_0: c_int,
        dilation_1: c_int,
        groups: c_int,
        s: MlxStream,
    ) -> c_int;
    fn mlx_quantized_matmul(
        res: *mut MlxArray,
        x: MlxArray,
        w: MlxArray,
        scales: MlxArray,
        biases: MlxArray,
        transpose: bool,
        group_size: MlxOptionalInt,
        bits: MlxOptionalInt,
        mode: *const c_char,
        s: MlxStream,
    ) -> c_int;
    fn mlx_dequantize(
        res: *mut MlxArray,
        w: MlxArray,
        scales: MlxArray,
        biases: MlxArray,
        group_size: MlxOptionalInt,
        bits: MlxOptionalInt,
        mode: *const c_char,
        global_scale: MlxArray,
        dtype: MlxOptionalDtype,
        s: MlxStream,
    ) -> c_int;

    fn mlx_fast_layer_norm(
        res: *mut MlxArray,
        x: MlxArray,
        weight: MlxArray,
        bias: MlxArray,
        eps: f32,
        s: MlxStream,
    ) -> c_int;
    fn mlx_fast_rms_norm(
        res: *mut MlxArray,
        x: MlxArray,
        weight: MlxArray,
        eps: f32,
        s: MlxStream,
    ) -> c_int;
    fn mlx_fast_rope(
        res: *mut MlxArray,
        x: MlxArray,
        dims: c_int,
        traditional: bool,
        base: MlxOptionalFloat,
        scale: f32,
        offset: c_int,
        freqs: MlxArray,
        s: MlxStream,
    ) -> c_int;
    fn mlx_fast_scaled_dot_product_attention(
        res: *mut MlxArray,
        queries: MlxArray,
        keys: MlxArray,
        values: MlxArray,
        scale: f32,
        window_size: c_int,
        mask_mode: *const c_char,
        mask_arr: MlxArray,
        sinks: MlxArray,
        force_fused: bool,
        s: MlxStream,
    ) -> c_int;
}

pub struct Stream(MlxStream);

impl Stream {
    pub fn init_gpu() -> Result<Self> {
        unsafe {
            mlx_set_error_handler(error_handler, ptr::null_mut(), None);
            let dev = mlx_device_new_type(MlxDeviceType::Gpu, 0);
            check("set_default_device", mlx_set_default_device(dev))?;
            mlx_device_free(dev);
            // Keep MLX buffer cache reasonable so resident memory stays well-behaved.
            let mut prev = 0usize;
            let _ = mlx_set_cache_limit(&mut prev, 256 * 1024 * 1024);
            let s = mlx_default_gpu_stream_new();
            ensure!(!s.ctx.is_null(), "Failed to acquire MLX GPU stream");
            Ok(Self(s))
        }
    }

    pub fn raw(&self) -> MlxStream {
        self.0
    }

    pub fn sync(&self) -> Result<()> {
        check("synchronize", unsafe { mlx_synchronize(self.0) })
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if !self.0.ctx.is_null() {
            unsafe {
                mlx_stream_free(self.0);
            }
        }
    }
}

pub fn clear_cache() {
    unsafe {
        let _ = mlx_clear_cache();
    }
}

pub struct Arr(MlxArray);

impl Arr {
    fn new_empty() -> Self {
        Self(unsafe { mlx_array_new() })
    }

    pub fn from_f32_scalar(val: f32) -> Self {
        Self(unsafe { mlx_array_new_float32(val) })
    }

    pub fn from_f32_slice(data: &[f32], shape: &[i32]) -> Result<Self> {
        let expected: usize = shape.iter().map(|&d| d as usize).product();
        ensure!(expected == data.len(), "f32 slice length mismatch");
        let raw = unsafe {
            mlx_array_new_data(
                data.as_ptr().cast(),
                shape.as_ptr(),
                shape.len() as c_int,
                MlxDtype::Float32,
            )
        };
        ensure!(!raw.ctx.is_null(), "mlx_array_new_data(f32) returned null");
        Ok(Self(raw))
    }

    pub fn from_u32_slice(data: &[u32], shape: &[i32]) -> Result<Self> {
        let expected: usize = shape.iter().map(|&d| d as usize).product();
        ensure!(expected == data.len(), "u32 slice length mismatch");
        let raw = unsafe {
            mlx_array_new_data(
                data.as_ptr().cast(),
                shape.as_ptr(),
                shape.len() as c_int,
                MlxDtype::Uint32,
            )
        };
        ensure!(!raw.ctx.is_null(), "mlx_array_new_data(u32) returned null");
        Ok(Self(raw))
    }

    pub fn raw(&self) -> MlxArray {
        self.0
    }

    pub fn ndim(&self) -> usize {
        unsafe { mlx_array_ndim(self.0) }
    }

    pub fn shape(&self) -> Vec<i32> {
        let n = self.ndim();
        if n == 0 {
            return Vec::new();
        }
        unsafe { std::slice::from_raw_parts(mlx_array_shape(self.0), n).to_vec() }
    }

    pub fn dtype(&self) -> MlxDtype {
        unsafe { mlx_array_dtype(self.0) }
    }

    pub fn eval(&self) -> Result<()> {
        check("array_eval", unsafe { mlx_array_eval(self.0) })
    }

    pub fn item_u32(&self) -> Result<u32> {
        self.eval()?;
        let mut out = 0u32;
        if self.dtype() == MlxDtype::Uint32 {
            check("item_uint32", unsafe {
                mlx_array_item_uint32(&mut out, self.0)
            })?;
            Ok(out)
        } else {
            let mut i = 0i32;
            check("item_int32", unsafe {
                mlx_array_item_int32(&mut i, self.0)
            })?;
            Ok(i as u32)
        }
    }

    pub fn astype(&self, dtype: MlxDtype, s: &Stream) -> Result<Self> {
        if self.dtype() == dtype {
            return Ok(self.clone());
        }
        let mut out = Self::new_empty();
        check("astype", unsafe {
            mlx_astype(&mut out.0, self.0, dtype, s.raw())
        })?;
        Ok(out)
    }

    pub fn add(&self, other: &Arr, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("add", unsafe {
            mlx_add(&mut out.0, self.0, other.0, s.raw())
        })?;
        Ok(out)
    }

    pub fn mul(&self, other: &Arr, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("multiply", unsafe {
            mlx_multiply(&mut out.0, self.0, other.0, s.raw())
        })?;
        Ok(out)
    }

    pub fn matmul(&self, other: &Arr, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("matmul", unsafe {
            mlx_matmul(&mut out.0, self.0, other.0, s.raw())
        })?;
        Ok(out)
    }

    pub fn gelu(&self, s: &Stream) -> Result<Self> {
        let dt = self.dtype();
        let inv_sqrt2 = Arr::from_f32_scalar(std::f32::consts::FRAC_1_SQRT_2).astype(dt, s)?;
        let half = Arr::from_f32_scalar(0.5).astype(dt, s)?;
        let one = Arr::from_f32_scalar(1.0).astype(dt, s)?;
        let scaled = self.mul(&inv_sqrt2, s)?;
        let mut e = Self::new_empty();
        check("erf", unsafe { mlx_erf(&mut e.0, scaled.0, s.raw()) })?;
        let gate = e.add(&one, s)?;
        let hx = self.mul(&half, s)?;
        hx.mul(&gate, s)
    }

    pub fn silu(&self, s: &Stream) -> Result<Self> {
        let mut sig = Self::new_empty();
        check("sigmoid", unsafe {
            mlx_sigmoid(&mut sig.0, self.0, s.raw())
        })?;
        self.mul(&sig, s)
    }

    pub fn reshape(&self, shape: &[i32], s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("reshape", unsafe {
            mlx_reshape(&mut out.0, self.0, shape.as_ptr(), shape.len(), s.raw())
        })?;
        Ok(out)
    }

    pub fn transpose(&self, axes: &[i32], s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("transpose_axes", unsafe {
            mlx_transpose_axes(&mut out.0, self.0, axes.as_ptr(), axes.len(), s.raw())
        })?;
        Ok(out)
    }

    pub fn swapaxes(&self, a1: i32, a2: i32, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("swapaxes", unsafe {
            mlx_swapaxes(&mut out.0, self.0, a1, a2, s.raw())
        })?;
        Ok(out)
    }

    pub fn expand_dims(&self, axes: &[i32], s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("expand_dims", unsafe {
            mlx_expand_dims_axes(&mut out.0, self.0, axes.as_ptr(), axes.len(), s.raw())
        })?;
        Ok(out)
    }

    pub fn squeeze(&self, axis: i32, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("squeeze", unsafe {
            mlx_squeeze_axis(&mut out.0, self.0, axis, s.raw())
        })?;
        Ok(out)
    }

    pub fn slice(&self, start: &[i32], stop: &[i32], s: &Stream) -> Result<Self> {
        let strides = vec![1i32; start.len()];
        let mut out = Self::new_empty();
        check("slice", unsafe {
            mlx_slice(
                &mut out.0,
                self.0,
                start.as_ptr(),
                start.len(),
                stop.as_ptr(),
                stop.len(),
                strides.as_ptr(),
                strides.len(),
                s.raw(),
            )
        })?;
        Ok(out)
    }

    pub fn take_axis(&self, indices: &Arr, axis: i32, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("take_axis", unsafe {
            mlx_take_axis(&mut out.0, self.0, indices.0, axis, s.raw())
        })?;
        Ok(out)
    }

    pub fn argmax(&self, axis: i32, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("argmax_axis", unsafe {
            mlx_argmax_axis(&mut out.0, self.0, axis, false, s.raw())
        })?;
        Ok(out)
    }

    pub fn conv2d(&self, weight: &Arr, stride: i32, padding: i32, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("conv2d", unsafe {
            mlx_conv2d(
                &mut out.0,
                self.0,
                weight.0,
                stride,
                stride,
                padding,
                padding,
                1,
                1,
                1,
                s.raw(),
            )
        })?;
        Ok(out)
    }

    pub fn quantized_matmul(
        &self,
        w: &Arr,
        scales: &Arr,
        biases: Option<&Arr>,
        group_size: i32,
        bits: i32,
        s: &Stream,
    ) -> Result<Self> {
        let mut out = Self::new_empty();
        let mode = c"affine";
        check("quantized_matmul", unsafe {
            mlx_quantized_matmul(
                &mut out.0,
                self.0,
                w.0,
                scales.0,
                biases.map_or(MlxArray::EMPTY, |b| b.0),
                true,
                MlxOptionalInt::some(group_size),
                MlxOptionalInt::some(bits),
                mode.as_ptr(),
                s.raw(),
            )
        })?;
        Ok(out)
    }

    pub fn dequantize(
        &self,
        scales: &Arr,
        biases: Option<&Arr>,
        group_size: i32,
        bits: i32,
        dtype: MlxDtype,
        s: &Stream,
    ) -> Result<Self> {
        let mut out = Self::new_empty();
        let mode = c"affine";
        check("dequantize", unsafe {
            mlx_dequantize(
                &mut out.0,
                self.0,
                scales.0,
                biases.map_or(MlxArray::EMPTY, |b| b.0),
                MlxOptionalInt::some(group_size),
                MlxOptionalInt::some(bits),
                mode.as_ptr(),
                MlxArray::EMPTY,
                MlxOptionalDtype::some(dtype),
                s.raw(),
            )
        })?;
        Ok(out)
    }

    pub fn layer_norm(&self, weight: &Arr, bias: &Arr, eps: f32, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("fast_layer_norm", unsafe {
            mlx_fast_layer_norm(&mut out.0, self.0, weight.0, bias.0, eps, s.raw())
        })?;
        Ok(out)
    }

    pub fn rms_norm(&self, weight: &Arr, eps: f32, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("fast_rms_norm", unsafe {
            mlx_fast_rms_norm(&mut out.0, self.0, weight.0, eps, s.raw())
        })?;
        Ok(out)
    }

    pub fn rope(&self, dims: i32, base: f32, offset: i32, s: &Stream) -> Result<Self> {
        let mut out = Self::new_empty();
        check("fast_rope", unsafe {
            mlx_fast_rope(
                &mut out.0,
                self.0,
                dims,
                false,
                MlxOptionalFloat::some(base),
                1.0,
                offset,
                MlxArray::EMPTY,
                s.raw(),
            )
        })?;
        Ok(out)
    }

    pub fn sdpa(
        &self,
        keys: &Arr,
        values: &Arr,
        scale: f32,
        mask_mode: &str,
        mask: Option<&Arr>,
        s: &Stream,
    ) -> Result<Self> {
        let mode = CString::new(mask_mode)?;
        let mut out = Self::new_empty();
        check("fast_sdpa", unsafe {
            mlx_fast_scaled_dot_product_attention(
                &mut out.0,
                self.0,
                keys.0,
                values.0,
                scale,
                -1,
                mode.as_ptr(),
                mask.map_or(MlxArray::EMPTY, |m| m.0),
                MlxArray::EMPTY,
                false,
                s.raw(),
            )
        })?;
        Ok(out)
    }
}

impl Clone for Arr {
    fn clone(&self) -> Self {
        let mut dst = Self::new_empty();
        let rc = unsafe { mlx_array_set(&mut dst.0, self.0) };
        assert_eq!(rc, 0, "mlx_array_set failed");
        dst
    }
}

impl Drop for Arr {
    fn drop(&mut self) {
        if !self.0.ctx.is_null() {
            unsafe {
                let _ = mlx_array_free(self.0);
            }
        }
    }
}

pub fn concat(arrays: &[&Arr], axis: i32, s: &Stream) -> Result<Arr> {
    let raws: Vec<MlxArray> = arrays.iter().map(|a| a.raw()).collect();
    let vec = unsafe { mlx_vector_array_new_data(raws.as_ptr(), raws.len()) };
    let mut out = Arr::new_empty();
    let rc = unsafe { mlx_concatenate_axis(&mut out.0, vec, axis, s.raw()) };
    unsafe {
        let _ = mlx_vector_array_free(vec);
    }
    check("concatenate_axis", rc)?;
    Ok(out)
}

pub fn load_safetensors(path: &Path, _s: &Stream) -> Result<HashMap<String, Arr>> {
    let cpath = CString::new(
        path.to_str()
            .ok_or_else(|| anyhow!("Non-UTF8 path: {}", path.display()))?,
    )?;
    let cpu = unsafe { mlx_default_cpu_stream_new() };
    let mut map = unsafe { mlx_map_string_to_array_new() };
    let mut meta = unsafe { mlx_map_string_to_string_new() };
    let rc = unsafe { mlx_load_safetensors(&mut map, &mut meta, cpath.as_ptr(), cpu) };
    unsafe {
        let _ = mlx_stream_free(cpu);
        let _ = mlx_map_string_to_string_free(meta);
    }
    if rc != 0 {
        unsafe {
            let _ = mlx_map_string_to_array_free(map);
        }
        return Err(take_last_error("load_safetensors", rc));
    }

    let it = unsafe { mlx_map_string_to_array_iterator_new(map) };
    let mut weights = HashMap::new();
    loop {
        let mut key_ptr: *const c_char = ptr::null();
        let mut val = Arr::new_empty();
        let next = unsafe { mlx_map_string_to_array_iterator_next(&mut key_ptr, &mut val.0, it) };
        if next != 0 {
            break;
        }
        let key = unsafe { CStr::from_ptr(key_ptr) }
            .to_string_lossy()
            .into_owned();
        weights.insert(key, val);
    }
    unsafe {
        let _ = mlx_map_string_to_array_iterator_free(it);
        let _ = mlx_map_string_to_array_free(map);
    }
    Ok(weights)
}
