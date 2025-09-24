LLVM_DIR="`pwd`/../../install-last_llvm_20"
export LLVM_CONFIG_PATH=$LLVM_DIR/bin
export MLIR_SYS_200_PREFIX=$LLVM_DIR
export TABLEGEN_200_PREFIX=$LLVM_DIR
export LD_LIBRARY_PATH=$LLVM_DIR/lib
export TARGET=x86_64-unknown-linux-gnu
export OUT_DIR=out_dir
export HOST=$TARGET
export OPT_LEVEL=0 
PATH=$LLVM_CONFIG_PATH:$PATH

