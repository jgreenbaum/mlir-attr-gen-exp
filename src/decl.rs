#![allow(dead_code)] // this is a library, it is expected for now

use tblgen::{Error, Record, RecordKeeper};
use crate::{context::GenContext, InternalError};

pub(super) fn capitalize(s: &str) -> String
{
    if s.len() == 0 { 
        return "".to_string();
    }

    let upper = s.chars().nth(0).unwrap().to_uppercase();
    format!("{upper}{}", s.split_at(1).1)
}

fn cpp_to_upper_camel_case(cpp_type: &str) -> String
{
    if cpp_type.contains("::") {
        let type_hier_names: Vec<String> = cpp_type.split("::").map(|st| st.to_string()).collect();
        let hier_names: Vec<String> = type_hier_names[1..].iter().map(|s| capitalize(s)).collect();
        hier_names.join("")
    } else {
        cpp_type.to_string()
    }
}

/*
/**
 * Takes a `tblgen` `cppType` value and converts it into the camel case prefix for the type's
 * C API bindings.
 */
#[allow(non_snake_case)]
fn _cpp_to_camelCase(cpp_type: &str) -> String
{
    let type_hier_names: Vec<String> = cpp_type.split("::").map(|st| st.to_string()).collect();
    let mut hier_names: Vec<String> = type_hier_names[2..].iter().map(|s| capitilize(s)).collect();
    let mut c_type_names = vec![type_hier_names[1].to_string()];
    c_type_names.append(&mut hier_names);
    
    c_type_names.join("")
}*/

use getset::Getters;

use crate::{error::GenError, gen_error};

#[derive(Getters, Debug)]
#[getset(get="pub(crate)")]
pub(super) struct CapiParam<'r> {
    pname: String,
    ptype: CapiType<'r>
}

impl<'r> CapiParam<'r> {
    pub(super) fn new(pname: String, ptype: CapiType<'r>) -> Self {
        CapiParam { pname: pname, ptype: ptype }
    }
}

#[derive(Getters)]
#[getset(get="pub(crate)")]
pub(super) struct CapiFnDecl<'r> {
    name: String,
    ret_type: Option<CapiType<'r>>,
    params: Vec<CapiParam<'r>>
}

impl<'r> CapiFnDecl<'r> 
{
    pub(super) fn new(name: String, ret_type: Option<CapiType<'r>>, params: Vec<CapiParam<'r>>)
        -> Self 
    {
        CapiFnDecl { name: name, ret_type: ret_type, params: params }
    }

    /**
     * Return the C API declaration of the function as a String
     */
    pub(super) fn capi_decl(&self, ctx: &mut GenContext, keeper: &RecordKeeper) -> Result<String, GenError>
    {
        let ret = if self.ret_type().is_some() {
            let ret_type = self.ret_type().as_ref().unwrap();
            if let CapiType::Primitive(ret_type_string) = ret_type 
                && ret_type_string.ends_with("StringAttr") {
                // The MLIR C API wraps StringAttr as MlirIdentifier
                "MlirIdentifier".into()
            } else {
                if ret_type.cpp_class_name()?.ends_with("StringAttr") {
                    // The MLIR C API wraps StringAttr as MlirIdentifier
                    "MlirIdentifier".into()
                } else {
                    ret_type.c_base_class_name(ctx, keeper)?
                }
            }
        } else {
            "void".into()
        };
        let mut decl = format!("{ret} {}(", self.name());
        let mut comma = "";
        for param in self.params().iter() {
            let capi_type = param.ptype().c_base_class_name(ctx, keeper)?;
            decl.push_str(format!("{}{} {}", 
                            comma, capi_type, param.pname()).as_str());
            comma = ", ";
        }
        decl.push(')');
        
        Ok(decl)
    }
}

/**
 * This objects enables translation between C++ types, wrapped or primitive C API types, and 
 * language binding types
 * 
 * In TableGen, some types are covered by `TblGen::Record`, while basic LLVM C++ types like 
 * `::llvm::StringRef` are represented as strings, and some types are just basic C types like 
 * `uint32_t`. Instances are constructed either from a string of the type, or from a Record 
 * if the Record is known. String types are first looked up in the `TblGen::RecordKeeper` because
 * TableGen records (perhaps just internal anonymous ones?) sometimes will store the C++ type name
 * even if there is a record for that type. An example is Enumations, which have a Record but 
 * often only the C++ string of the type is used in Records that reference the Enumerations. So 
 * a `CapiType` object created from a String may end up being instantiated as the TableGen enum
 * variant.
 */
#[derive(Clone, Debug)]
pub(super) enum CapiType<'r> {
    Primitive(String),
    TableGen(Record<'r>),
}

impl<'r> CapiType<'r> 
{
    pub(super) fn new_tblgen(rec: Record<'r>) -> Self { CapiType::TableGen(rec) }

    /**
     * Wrap a type provided as a C++ string
     * 
     * First look it up in the record keeper defs, it could be something like an enum
     * value which needs to get converted to its base type.
     */
    pub(super) fn new_primitive(prim_type: String, keeper: &'r RecordKeeper<'r>) -> Self 
    { 
        if let Ok(record) = keeper.def(prim_type.as_str()) {
            Self::new_tblgen(record)
        } else {
            CapiType::Primitive(prim_type) 
        }
    }

    pub(super) fn record(&'r self) -> Option<&'r Record<'r>>
    {
        if let CapiType::TableGen(record) = self {
            Some(record)
        } else {
            None
        }
    }

    /**
     * Returns the fully qualified C++ type name
     * 
     * Ex: "::circt::sv::MacroIdentAttr"
     */
    pub fn cpp_type(&'r self) -> Result<&'r str, Error> {
        match self {
            CapiType::Primitive(s) => Ok(s.as_str()),
            CapiType::TableGen(record) => record.str_value("cppType")
        }
    }

    /** 
     * Return the unqualified C++ type name
     * 
     * Ex: "MacroIdentAttr"* 
     */
    pub fn cpp_class_name(&'r self) -> Result<&'r str, GenError> {
        match self {
            CapiType::Primitive(s) => Ok(s.as_str()),
            CapiType::TableGen(record) => {
                match record.str_value("cppClassName") {
                    Ok(class_name) => Ok(class_name),
                    Err(_) => {
                        // Anonymous EnumParameter objects seem to not have cppClassName, but
                        // do have the cppType value. If that is what we have then return just
                        // the unqualified type. (Maybe this should be the default?) 
                        let cpp_type = if let Ok(cpp_type) = record.str_value("cppType") {
                            cpp_type
                        } else if let Ok(bare_type) = record.str_value("type") {
                            bare_type
                        } else {
                            return Err(gen_error!(format!("No cppClassName,cppType, or type on CapiType {}", record)));
                        };
                        let Some(class_name) = cpp_type.split("::").last() else {
                            return Err(gen_error!(format!("cppType is not a qualified C++ identifier {}", record)));
                        };
                        Ok(class_name)
                    }
                }
            }
        }
    }

    /**
     * Return the base C++ type
     * 
     * These are the wrapped C types used to pass C++ objects through the C API
     * 
     * Ex: `MlirAttribute`
     */
    pub fn cpp_base_class_name(&'r self, ctx: &mut GenContext, keeper: &'r RecordKeeper<'r>) -> Result<String, GenError> {
        println!("cpp_base_class_name {:?}", self);
        match self {
            CapiType::Primitive(s) => {
                if s.contains("::") {
                    if s.ends_with("Attr") || s.ends_with("Attribute") {
                        // Covers both *Attr and ::mlir::Attribute
                        return Ok("MlirAttribute".into());
                    } else if s.ends_with("StringRef") {
                        return Ok("MlirStringRef".into()); 
                    } else if s.ends_with("Type") {
                        return Ok("MlirType".into())
                    } else if s.ends_with("MLIRContext *") {
                        return Ok("MlirContext".into())
                    } else {
                        return Err(gen_error!(
                                    format!("Failed to map primitive '{s}' to CAPI type")));
                    }
                } else {
                    Ok(s.clone())
                }
            },
            CapiType::TableGen(record) => {
                match record.str_value("cppBaseClassName") {
                    Ok(base) => Ok(base.to_string()),
                    Err(_) => {
                        // Is this an EnumParameters? If so then return uint32_t
                        if record.subclass_of("EnumParameter") {
                            Ok("uint32_t".into())
                        } else if record.subclass_of("ArrayRefParameter") {
                            // todo!("Array Parameters not yet implemented");
                            return Ok(ctx.record_array_ref(*record)?);
                        } else if record.subclass_of("Attr") { 
                            return Ok("MlirAttribute".into());
                        } else if record.subclass_of("Type") { 
                            return Ok("MlirType".into());
                        } else if record.subclass_of("CArg") {
                            if let Ok(c_type) = record.str_value("type") {
                                return Ok(c_type.to_string());
                            } else {
                                return Err(gen_error!(format!("Missing type on CArg {}", record)));
                            }
                        } else {
                            // Is this something Primitive knows how to parse?
                            if let Ok(cpp_type) = record.str_value("cppType") {
                                let wrapped_cpp_type = CapiType::new_primitive(cpp_type.into(), keeper);
                                if let Ok(base_type) = wrapped_cpp_type.cpp_base_class_name(ctx, keeper) {
                                    return Ok(base_type);
                                }
                            }
                            Err(gen_error!(format!("Unhandled record type: {:?}", record)))
                        }
                    }
                }
            }
        }
    }

    /**
     * Return the base C API type for  C type
     * 
     * Ex: For types with cpp_base_class_name = ::mlir::Attribute, returns MlirAttribute
     */
    pub fn c_base_class_name(&'r self, ctx: &mut GenContext, keeper: &'r RecordKeeper<'r>) -> Result<String, GenError> {
        /* match self {
            WrappedType::Primitive(s) => Ok(s.clone()),
            WrappedType::TableGen(_) 
                                      => Ok(cpp_to_upper_camel_case(self.cpp_base_class_name()?))
        } */
       Ok(cpp_to_upper_camel_case(self.cpp_base_class_name(ctx, keeper)?.as_str()))
       // Ok(self.cpp_base_class_name()?.to_string())
    }

    /**
     * Return true if this type must be wrapped when passed through the C API. LLVM's C API support
     * provides wrap/unwrap to cast C API opaque types into/out of C++ types. For example, any 
     * *Attribute C++ object is wrapped into an MlirAttribute C opaque type.
     */
    pub fn is_wrapped(&'r self, ctx: &mut GenContext, keeper: & RecordKeeper) 
        -> Result<bool,GenError>
    {
        // Might want to cache these results, but not sure its worth the premature optimization
        Ok(self.cpp_class_name()? != self.c_base_class_name(ctx, keeper)?)
    }

    /**
     * Return the C++ namespace of the type
     */
    pub fn cpp_namespace(&'r self) -> Result<Option<String>, Error> {
        match self {
            CapiType::Primitive(_) => Ok(None),
            CapiType::TableGen(record) 
                                      => Ok(Some(record.str_value("cppNamespace")?.to_string()))
        }
    }
}

