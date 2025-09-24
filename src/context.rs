//! Codegen Context
//! 
//! You'll see this passed around as `&mut` to what seem like accessor functions, but
//! since we use lazy type discovery the context may be updated when encountering a new
//! type that we need to generate code for only once.


use std::{collections::HashSet, fs::OpenOptions, io::Write, path::{Path, PathBuf}};

use getset::{Getters, MutGetters};
use regex::Regex;
use tblgen::Record;

use crate::{error::{GenError,InternalError}, gen_error, GenSpec, CapiType};

#[allow(dead_code)]
#[derive(Getters,MutGetters)]
#[getset(get = "pub(super)",get_mut = "pub(super)")]
pub struct GenContext {
    dialect: String,

    /**
     * Table of array types
     * 
     * This field keeps track of wrapped "*Arrayref" types that have already been declared so 
     * that they are decl'd only once. The key is the unqualified C++ typename of the 
     * `ArrayRef<CppType>` type being wrapped. See {Self::record_array_ref}.
     * 
     */
    pub(super) dialect_array_refs: HashSet<String>,
    out_dir: PathBuf,

    rust_writer: Box<dyn Write>,
    c_header_writer: Box<dyn Write>,
    cpp_writer: Box<dyn Write>
}

impl GenContext
{
    /**
     * Create the output directory structure, and open the output files
     * 
     * It is assumed that this is being run from a `build.rs` build script. After 
     * generating these files in the `OUT_DIR`, the c code is compiled by code in the build script,
     * then the rust is included in a static file in the crate (just like if using `bindgen`).
     * 
     * `dialect` - The name of the dialect's cpp namespace, e.g. `sv`
     * `tblgen_dialect` - The name of the dialect used in TableGen Records, e.g. 'SVDialect'
     */
    pub(super) fn new(out_dir: &Path, dialect: &str) -> Result<Self, std::io::Error>
    {
        // Create the output dirs if they don't't exist
        if !std::fs::exists(&out_dir)? {
                std::fs::create_dir(&out_dir)?;
        }

        // Rust output goes directly in out_dir
        let mut rust_path = PathBuf::from(out_dir);
        rust_path.push(format!("{dialect}_sys.rs"));
        
        // Let's put the C++ code in a subdirectory, makes it more clear
        let inc_dir = GenSpec::c_include_dir(&PathBuf::from(out_dir));
        if !std::fs::exists(&inc_dir)? {
                std::fs::create_dir_all(&inc_dir)?;
        }
        let src_dir = GenSpec::c_src_dir(&PathBuf::from(out_dir));
        if !std::fs::exists(&src_dir)? {
                std::fs::create_dir_all(&src_dir)?;
        }

        let mut header_path = PathBuf::from(&inc_dir);
        header_path.push(format!("{dialect}-capi.h"));
        let mut cpp_path = PathBuf::from(&src_dir);
        cpp_path.push(format!("{dialect}-capi.cpp"));

        let mut file_options = OpenOptions::new();
        file_options
            .create(true)
            .truncate(true)
            .write(true);

        Ok(GenContext { 
            dialect: dialect.into(),
            out_dir: PathBuf::from(out_dir),
            dialect_array_refs: HashSet::new(),
            rust_writer: Box::new(file_options.open(rust_path)?), 
            c_header_writer: Box::new(file_options.open(header_path)?),
            cpp_writer: Box::new(file_options.open(cpp_path)?)
        })
    } 

    pub(super) fn tblgen_dialect(&self) -> String 
    {
        format!("{}Dialect", self.dialect)
    }

    /**
     * Emit decls for new "ArrayRefs"
     * 
     * It is common for `ArrayRef<type>` objects to be passed as constructor arguments. For example
     * the HW dialect InnerSymAttr default builder takes an 
     * `::llvm::ArrayRef<InnerSymPropertiesAttr>`. There isn't a "top level" `MlirArrayRef` object
     * like MlirAttr. I'm following the design pattern of the way that tblgen-rs wraps `ArrayRef`s:
     *   * In the C++ file (or a header), define wrapped "*ArrayRef" C++ types:
     *      ```
     *      DEFINE_SIMPLE_CONVERSION_FUNCTIONS(ArrayRef<Record>, TableGenRecordArrayRef);
     *      DEFINE_SIMPLE_CONVERSION_FUNCTIONS(ArrayRef<RecordVal>, TableGenRecordValArrayRef);
     *      ```
     *   * In the C header, define opaque C pointers to the *ArrayRef C++ types:
     *      ```
     *      typedef struct TableGenRecordArray *TableGenRecordArrayRef;
     *      typedef struct TableGenRecordValArray *TableGenRecordValArrayRef;
     *      ```
     *   * In the C API decls, use the opaque pointers, and in the C++ unwrap/wrap to C++ 
     *     "*ArrayRefs"
     *      Example: `tblgen-rs/cc/lib/Record.cpp` 
     *      ```
     *      TableGenRecordValRef tableGenRecordGetFirstValue(TableGenRecordRef record_ref) {
     *          return wrap(unwrap(record_ref)->getValues().begin());
     *      }
     *      TableGenRecordValRef tableGenRecordValNext(TableGenRecordRef record,
     *                                              TableGenRecordValRef current) {
     *          auto next = std::next(ArrayRef<RecordVal>::iterator(unwrap(current)));
     *          if (next == unwrap(record)->getValues().end()) {
     *              return nullptr;
     *          }
     *          return wrap(next);
     *      }
     *      ```
     */
    pub(super) fn record_array_ref(&mut self, rec: Record) -> Result<String,GenError>
    {
        let re = Regex::new("::llvm::ArrayRef<([^>]+)>").unwrap();
        let rec_type = CapiType::new_tblgen(rec);
        let array_type = rec_type.cpp_type()?;
        let contained_object_type = {
            let Some(captures) = re.captures(array_type) else {
                return Err(gen_error!(
                            format!("ArrayRef object type not found in record {:?}", rec)));
            };
            captures.get(1).unwrap().as_str().to_string()
        };
        let cpp_base_type = format!("{}{}ArrayRef", self.dialect(), contained_object_type);
        let c_struct_type = format!("{}{}Array", self.dialect(), contained_object_type);        
        if self.dialect_array_refs.insert(contained_object_type.clone()) {
            // Emit decls on first encounter
            let c_typedef = format!("typedef struct {c_struct_type} *{cpp_base_type};\n");
            self.c_header_writer_mut().write_all(c_typedef.as_bytes())?;
            // self.cpp_writer_mut().write_all(c_typedef.as_bytes())?;
            self.cpp_writer_mut().write_all(
                    format!("DEFINE_SIMPLE_CONVERSION_FUNCTIONS({array_type},{cpp_base_type});\n")
                            .as_bytes())?;
        }
        Ok(cpp_base_type)
    }


    /* pub(super) fn register_type(&'c mut self, record: &'c Record) 
    {
        let wrapped = WrappedType::new_tblgen(record);

        self.type_table.insert(wrapped.cpp_type().unwrap().into(), wrapped).unwrap();
    } */
}