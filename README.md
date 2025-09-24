# An Experiment in Generating MLIR C API Calls for ODS Dialects

MLIR dialects often define attributes. These attributes cannot be constructed or their values access through the MLIR C API like operations can. If the dialect doesn't provide C API bindings for its attributes then you cannot use them with non-C++ MLIR language bindings that use the C API. 

This Rust crate is an experiment in generating the C API for MLIR ODS dialects like those from
the (CIRCT Projerct)[circt.llvm.org]. It uses (tblgen-rs)[https://github.com/mlir-rs/tblgen-rs] to discover dialect attributes, and then generates the following C API calls:
* dialectAttributeIsAXXX 
* dialectAttrGet if a default getter is configured
* dialectAttrGetAltN for custom builders

For example, for the (CIRCT SV dialect)[https://circt.llvm.org/docs/Dialects/SV/#attributes-61] `MacroIdentAttr`, the following calls are generated:

```
MLIR_CAPI_EXPORTED MlirAttribute svMacroIdentAttrGet(MlirContext context, MlirAttribute ident);
MLIR_CAPI_EXPORTED MlirAttribute svMacroIdentAttrGetAlt1(MlirContext context, MlirStringRef ident);
MLIR_CAPI_EXPORTED MlirAttribute svMacroIdentAttrGetAlt2(MlirAttribute ident);
MLIR_CAPI_EXPORTED bool svAttributeIsAMacroIdentAttr(MlirAttribute attr);
MLIR_CAPI_EXPORTED MlirAttribute svMacroIdentAttrGetIdent(MlirAttribute attr);
```

In `svMacroIdentAttrGetAlt2`, the `MlirAttribute ident` must be a `mlir::FlatSymbolRefAttr` or a `mlir::StringAttr`.

What I found is that most of what you need is here. One major gap no support for ArrayRef attribute values, but that won't be too hard to add.

# Building

In addition to a recent stable Rust, you'll need a build of the CIRCT dialects.

## Build CIRCT

You'll need an install of CIRCT+MLIR. I've been using the last CIRCT commit based on LLVM 20 (since that is the latest stable and latest supported by tblgen-rs), which is (2898a517d)[https://github.com/llvm/circt/commit/2898a517d94ae93059ecc7989e66b9c387bd2133]. I build with this:
```
$ cd circt
$ mkdir build; cd build
$ cmake -G Ninja ../llvm/llvm \
   -DCMAKE_BUILD_TYPE=Debug \
   -DLLVM_ENABLE_PROJECTS=mlir \
   -DLLVM_TARGETS_TO_BUILD="Native" \
   -DLLVM_ENABLE_ASSERTIONS=ON \
   -DLLVM_EXTERNAL_PROJECTS=circt \
   -DLLVM_EXTERNAL_CIRCT_SOURCE_DIR=.. \
   -DCIRCT_SLANG_FRONTEND_ENABLED=ON \
   -DLLVM_BUILD_LLVM_DYLIB=1 \
   -DLLVM_PARALLEL_LINK_JOBS=5 \
   -DCMAKE_INSTALL_PREFIX=../../install-last_llvm_20
``` 

## Build and Run the Generator

```
$ cd mlir-attr-gen
$ . env.sh # Of course update to your install
$ cargo run
```

This will product the C headers and C++ sources, then compile the library. The output directory is currently hardcoded as `out_dir` (though you still must set it in your env.sh). The console
output is noisy, because this is all designed to be run from within a Rust "build script" that
executes during the build process ... here we run it standalone so we can more easily examine the output and debug.