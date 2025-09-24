use tblgen::{Record, RecordKeeper, TypedInit};

use crate::decl::capitalize;
use crate::gen_error;

use crate::error::*;

use crate::{context::GenContext, error::GenError, CapiFnDecl, CapiParam, CapiType};



pub fn gen_attr_capi<'c>(ctx: &'c mut GenContext, keeper: &'c RecordKeeper, attr_rec: &Record) -> Result<(),GenError>
{
    gen_builders(ctx, keeper, attr_rec)?;
    gen_attr_isa(ctx, keeper, attr_rec)?;
    gen_accessors(ctx, keeper, attr_rec)?;

    Ok(())
}

fn gen_accessors<'c>(ctx: &'c mut GenContext, keeper: &'c RecordKeeper, rec: &Record) 
    -> Result<(), GenError>
{
    if !rec.bit_value("genAccessors")? {
        return Ok(());
    }
    let rec_wrap = CapiType::new_tblgen(*rec);

    let captitalize_arg_name = |arg_name: &str| -> String {
        if arg_name.contains("_") {
            let mut name = "".to_string();
            for frag in arg_name.split("_") {
                name.push_str(capitalize(frag).as_str());
            }
            name
        } else {
            capitalize(arg_name)
        }
    };

    let p_dag = rec.dag_value("parameters")?;
    for (arg_name, arg_type) in p_dag.args() {
        let accessor_name = format!("{}{}Get{}", 
            ctx.dialect().to_lowercase(), rec_wrap.cpp_class_name()?, captitalize_arg_name(arg_name));
        let accessor_ret_type = match arg_type {
            TypedInit::String(string_init) => {
                // Not sure if this is going to have the double "" thing like in 
                // dag_arg_to_capi_param below. Being proactive. This code should get refactored
                // TODO: Understand where the extra "" is coming from. 
                let mut si_string = string_init.to_string();
                // Remove surrounding quotes if present.
                let si_bytes = si_string.as_bytes();
                if !si_bytes.is_empty() && si_bytes[0] == b'"' && si_bytes[si_bytes.len() - 1] == b'"' {
                    si_string = si_string[1..si_string.len() - 1].to_string();
                }
                CapiType::new_primitive(si_string, keeper)
            },
            TypedInit::Def(def) => {
                CapiType::new_tblgen(def.into())
            }
            _ => {
                return Err(gen_error!("Unexpected Init type {:?}".to_owned()));
            }
        };

        // return type special cases
        if let Some(attr_type_rec) = accessor_ret_type.record() 
                && attr_type_rec.subclass_of("ArrayRefParameter") {
            // ArrayAttrs don't play well with the C API
            continue;
        }
        // Make sure it is a C base type vs a CPP object that we obviously can't return 
        // through the C API. An example is circt::hw::ParamExprAttr's opcode parameter
        // which is of type circt::hw::PEO. It is a C++ "enum class", but not a TableGen enum.
        if !accessor_ret_type.is_wrapped(ctx, keeper)? {
            match accessor_ret_type.c_base_class_name(ctx, keeper)?.as_str() {
                "bool" | "uint32_t" | "uint64_t" => (),
                _ => {
                    println!("Not creating accessor for field {} with non-CAPI type {}",
                             arg_name, accessor_ret_type.cpp_type()?);
                    continue
                }
            }
        }
        
        let accessor_params = vec![CapiParam::new("attr".into(), rec_wrap.clone())];
        let decl = CapiFnDecl::new(accessor_name, Some(accessor_ret_type.clone()), accessor_params);

        let decl_string = format!("MLIR_CAPI_EXPORTED {};\n", decl.capi_decl(ctx, keeper)?);
        ctx.c_header_writer_mut().write_all(decl_string.as_bytes())?;

        let body_string = if accessor_ret_type.cpp_base_class_name(ctx, keeper)?.starts_with("uint") {
            // No wrap for primitive types
            format!("{} {{\n\treturn ({}){}.get{}();\n}}\n", 
                    decl.capi_decl(ctx, keeper)?,
                    accessor_ret_type.c_base_class_name(ctx, keeper)?,
                    gen_unwrap(ctx, keeper, &decl.params()[0], "")?,
                    captitalize_arg_name(arg_name))
        } else {
            format!("{} {{\n\treturn wrap({}.get{}());\n}}\n", 
                    decl.capi_decl(ctx, keeper)?, 
                    gen_unwrap(ctx, keeper, &decl.params()[0], "")?,
                    captitalize_arg_name(arg_name))
        };
        ctx.cpp_writer_mut().write_all(body_string.as_bytes())?;
    }

    Ok(())
}

fn gen_builders<'c>(ctx: &'c mut GenContext, keeper: &'c RecordKeeper, rec: &'c Record) 
    -> Result<(),GenError>
{
    let rec_wrap = CapiType::new_tblgen(*rec);

    let dag_arg_to_capi_param = |arg_name: &str, arg_type: &TypedInit<'c>| -> Result<Option<CapiParam<'c>>, GenError> {
        let capi_param = match arg_type {
            TypedInit::String(si) => {
                // TODO: Understand where the extra "" is coming from.
                let mut si_string = si.to_string();
                // Remove surrounding quotes if present.
                let si_bytes = si_string.as_bytes();
                if !si_bytes.is_empty() && si_bytes[0] == b'"' && si_bytes[si_bytes.len() - 1] == b'"' {
                    si_string = si_string[1..si_string.len() - 1].to_string();
                }
                CapiParam::new(arg_name.into(), CapiType::new_primitive(si_string, keeper))
            }
            TypedInit::Def(di) => {
                let rec: Record = Record::from(*di);
                if rec.subclass_of("ArrayRefParameter") {
                    // this is a bit of a special case. What I see is that calls with
                    // ArrayRef<SomeType> * are skipped in the hand written C APIs. Either
                    // I haven't found the right example, or they just can't be supported. For
                    // now I'll just punt
                    return Ok(None)
                }
                CapiParam::new(arg_name.into(), CapiType::new_tblgen(rec))
            }
            other => return Err(gen_error!(format!("Unexpected Init type: {:?}", other)))
        };
        Ok(Some(capi_param))
    };

    // Do we need to generate a default builder?
    loop { // allow for non-local exit when arrayref param found
        if rec.bit_value("skipDefaultBuilders")? == false {
            let fn_name = format!("{}{}Get", ctx.dialect().to_lowercase(), 
                                                rec_wrap.cpp_class_name()?);
            // circt/llvm/mlir/tools/mlir-tblgen/AttrOrTypeDefGen.cpp:457
            // DefGen::emitDefaultBuilder always adds a context arg
            let mut fn_args: Vec<CapiParam> = Vec::new();
            fn_args.push(CapiParam::new("context".to_owned(), 
                                        CapiType::new_primitive("::mlir::MLIRContext *".to_owned(), 
                                        keeper)));
            let p_dag = rec.dag_value("parameters")?;
            for (arg_name, arg_type) in p_dag.args() {
                let Some(param) = dag_arg_to_capi_param(arg_name, &arg_type)? else {
                    // dag_arg_to_capi_param says we should skip this default builder 
                    // because it has an ArrayRef parameter or something like that
                    break;
                };

                // This is a convenient place to filter out special cases and such
                /* if param.ptype().c_base_class_name(ctx, keeper)?
                    == param.ptype().cpp_base_class_name(ctx, keeper)? {
                    // This isn't a wrapped type. Make sure it isn't a C++ class type, which 
                    // obviously can't go across the C API
                    match param.ptype().c_base_class_name(ctx, keeper)?.as_str() {
                        "bool" | "uint32_t" | "uint64_t" => (),
                        _ => {
                            // Not a CAPI type. Punt.
                            break;
                        }
                    }
                } */
                
                fn_args.push(param);
            }
            let decl = CapiFnDecl::new(fn_name, Some(rec_wrap.clone()), fn_args);

            // Write decl to header
            // TODO: doc comment from Record
            let decl_string = format!("MLIR_CAPI_EXPORTED {};\n", decl.capi_decl(ctx, keeper)?);
            ctx.c_header_writer_mut().write_all(decl_string.as_bytes())?;

            // todo!("write body");
            write_cpp_builder_def(ctx, keeper, &decl)?;
        }
        break;
    }
    // TODO: Accessors for each param, regardless of skipDefaultBuilders

    if let Ok(builders) = rec.list_value("builders") {
        let mut alt_count = 1;
        for builder in builders.iter() {
            loop {
                let TypedInit::Def(builder_def) = builder else {
                    return Err(gen_error!(format!("expected definit, found {:?}", builder)));
                };
                let builder_rec: Record = builder_def.into();
                // mlir/tools/mlir-tblgen/AttrOrTypeDefGen.cpp:502
                // Don't generate builders with an empty body. Why tblgen generated these in 
                // the first place is apparently not a consideration.
                if let Ok(builder_body) = builder_rec.str_value("body") && builder_body == "" {
                    break;
                }
                let fn_name = format!("{}{}GetAlt{}", ctx.dialect().to_lowercase(), 
                                                    rec_wrap.cpp_class_name()?, alt_count);
                alt_count += 1;
                let mut fn_args: Vec<CapiParam> = Vec::new();
                let p_dag = builder_rec.dag_value("dagParams")?;
                // let mut dag_args = p_dag.args().peekable();
                if let Ok(bit) = builder_rec.bit_value("hasInferredContextParam") && bit == false {
                    fn_args.push(CapiParam::new("context".to_owned(), 
                                        CapiType::new_primitive("::mlir::MLIRContext *".to_owned(), 
                                        keeper)));
                }
                // if dag_args.peek().is_some() {
                    for (arg_name, arg_type) in p_dag.args() {
                        let Some(param) = dag_arg_to_capi_param(arg_name, &arg_type)? else {
                            // dag_arg_to_capi_param says we should skip this default builder 
                            // because it has an ArrayRef parameter or something like that
                            break;
                        };
                        fn_args.push(param);
                    }
                /*} else {
                    // I think these *always* just take a contextx
                    fn_args.push(CapiParam::new("context".to_owned(), 
                                        CapiType::new_primitive("::mlir::MLIRContext *".to_owned(), 
                                        keeper)));
                }*/
                let decl = CapiFnDecl::new(fn_name, Some(rec_wrap.clone()), fn_args);

                // Write decl to header
                // TODO: doc comment from Record
                let decl_string = format!("MLIR_CAPI_EXPORTED {};\n", decl.capi_decl(ctx, keeper)?);
                ctx.c_header_writer_mut().write_all(decl_string.as_bytes())?;
                
                // Definition
                write_cpp_builder_def(ctx, keeper, &decl)?;
                break;
            }
         }
     }
 
     Ok(())
 }
 
fn write_cpp_builder_def(ctx: &mut GenContext, keeper: &RecordKeeper, decl: &CapiFnDecl)
    -> Result<(), GenError>
{
    let cpp_decl = format!("{} ", decl.capi_decl(ctx, keeper)?);
    ctx.cpp_writer_mut().write_all(cpp_decl.as_bytes())?;

    let mut body = format!("{{\n\treturn wrap({}::get(",
                            decl.ret_type().as_ref().unwrap().cpp_class_name()?);
    let mut comma = "";
    for param in decl.params() {
        ctx.cpp_writer_mut().write_fmt(format_args!("\n\t/* {:?}f */", param))?;
        println!("param {}, type: {:?}", param.pname(), param.ptype());
        println!("cpp_name = {}, c_name = {}", 
                param.ptype().cpp_class_name()?,
                param.ptype().c_base_class_name(ctx, keeper)?);
        body.push_str(gen_unwrap(ctx, keeper, param, comma)?.as_str());
        comma = ", ";
    }
    body.push_str("));\n}\n");
    ctx.cpp_writer_mut().write_all(body.as_bytes())?;

    Ok(())
}
 
 /**
  * `cpp_type` is and upper camel string
  */
 fn gen_attr_isa(ctx: &mut GenContext, keeper: &RecordKeeper, attr_rec: &Record) 
     -> Result<(),GenError>
 {
     // Declaration
     let attr_type = CapiType::new_tblgen(*attr_rec);
     let fn_name = format!("{}AttributeIsA{}", ctx.dialect().to_lowercase(), 
                                               attr_type.cpp_class_name()?);
     let fn_args = vec![CapiParam::new("attr".into(), attr_type.clone())];
     let fn_ret = CapiType::Primitive("bool".into());
     // (MlirAttribute attr)");
     let decl = CapiFnDecl::new(fn_name, Some(fn_ret), fn_args);

    // Write decl to header
    // TODO: doc comment from Record
    let isa_decl = format!("MLIR_CAPI_EXPORTED {};\n", decl.capi_decl(ctx, keeper)?);
    ctx.c_header_writer_mut().write_all(isa_decl.as_bytes())?;

    // Definition
    let def = format!("{} {{\n\
        \treturn llvm::isa<{}>(unwrap(attr));\n\
    }};", decl.capi_decl(ctx, keeper)?, attr_type.cpp_type()?);
    // Write def to cpp file
    let Ok(_) = ctx.cpp_writer_mut().write_fmt(format_args!("{def}\n")) else {
        return Err(gen_error!("Write failed".into()).into());
    };

    Ok(())
}

fn gen_unwrap(ctx: &mut GenContext, keeper: &RecordKeeper, param: &CapiParam, comma: &str)
    -> Result<String, GenError>
{
    if param.ptype().is_wrapped(ctx, keeper)? {
        if param.ptype().cpp_type()?.ends_with("MLIRContext *") {
            // Just unwrap this, it unwraps to the correct type
            Ok(format!("unwrap({})", param.pname()))
        } else if let Some(ptype_record) = param.ptype().record() && ptype_record.subclass_of("EnumParameter") {
            // No wrapping on enums passed as uints
            Ok(format!("{}symbolize{}({}).value()", 
                comma, 
                param.ptype().cpp_class_name()?,
                param.pname()))
        } else {
            Ok(format!("{}llvm::cast<{}>(unwrap({}))", 
                      comma, 
                      param.ptype().cpp_type()?, 
                      param.pname()))
        }
    } else {
        Ok(format!("{}{}", comma, param.pname()))
    }
}
