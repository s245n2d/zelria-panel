use std::io::Cursor;

/// Represents a parsed Java constant pool entry (JVM Specification §4.4)
#[derive(Debug, Clone)]
pub enum JavaConstant {
    Utf8(String),
    Integer(i32),
    Float(f32),
    Long(i64),
    Double(f64),
    Class { name_index: u16 },
    String { string_index: u16 },
    Fieldref { class_index: u16, name_and_type_index: u16 },
    Methodref { class_index: u16, name_and_type_index: u16 },
    InterfaceMethodref { class_index: u16, name_and_type_index: u16 },
    NameAndType { name_index: u16, descriptor_index: u16 },
    MethodHandle { reference_kind: u8, reference_index: u16 },
    MethodType { descriptor_index: u16 },
    InvokeDynamic { bootstrap_method_attr_index: u16, name_and_type_index: u16 },
    Unusable,
}

/// A parsed method inside a Java .class file
#[derive(Debug, Clone)]
pub struct JavaMethod {
    pub access_flags: u16,
    pub name: String,
    pub descriptor: String,
    pub code_bytecode: Option<Vec<u8>>,
    pub referenced_strings: Vec<String>,
    pub referenced_bukkit_methods: Vec<String>,
}

/// A parsed Java Class
#[derive(Debug, Clone)]
pub struct JavaClassFile {
    pub this_class_name: String,
    pub super_class_name: String,
    pub interfaces: Vec<String>,
    pub methods: Vec<JavaMethod>,
    pub constant_strings: Vec<String>,
}

pub fn parse_java_class(bytes: &[u8]) -> Option<JavaClassFile> {
    if bytes.len() < 10 {
        return None;
    }
    let mut cursor = Cursor::new(bytes);

    // 1. Magic bytes: 0xCAFEBABE
    let magic = read_u32(&mut cursor)?;
    if magic != 0xCAFEBABE {
        return None;
    }

    let _minor_version = read_u16(&mut cursor)?;
    let _major_version = read_u16(&mut cursor)?;

    // 2. Constant Pool
    let cp_count = read_u16(&mut cursor)? as usize;
    if cp_count == 0 {
        return None;
    }

    let mut constant_pool: Vec<JavaConstant> = Vec::with_capacity(cp_count);
    constant_pool.push(JavaConstant::Unusable); // 1-indexed

    let mut i = 1;
    while i < cp_count {
        let tag = read_u8(&mut cursor)?;
        match tag {
            1 => {
                // CONSTANT_Utf8
                let len = read_u16(&mut cursor)? as usize;
                let pos = cursor.position() as usize;
                if pos + len > bytes.len() {
                    return None;
                }
                let s = String::from_utf8_lossy(&bytes[pos..pos + len]).to_string();
                cursor.set_position((pos + len) as u64);
                constant_pool.push(JavaConstant::Utf8(s));
                i += 1;
            }
            3 => {
                let v = read_u32(&mut cursor)? as i32;
                constant_pool.push(JavaConstant::Integer(v));
                i += 1;
            }
            4 => {
                let v = f32::from_bits(read_u32(&mut cursor)?);
                constant_pool.push(JavaConstant::Float(v));
                i += 1;
            }
            5 => {
                let v = read_u64(&mut cursor)? as i64;
                constant_pool.push(JavaConstant::Long(v));
                constant_pool.push(JavaConstant::Unusable); // 8-byte constants take 2 slots
                i += 2;
            }
            6 => {
                let v = f64::from_bits(read_u64(&mut cursor)?);
                constant_pool.push(JavaConstant::Double(v));
                constant_pool.push(JavaConstant::Unusable);
                i += 2;
            }
            7 => {
                let name_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::Class { name_index });
                i += 1;
            }
            8 => {
                let string_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::String { string_index });
                i += 1;
            }
            9 => {
                let class_index = read_u16(&mut cursor)?;
                let name_and_type_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::Fieldref { class_index, name_and_type_index });
                i += 1;
            }
            10 => {
                let class_index = read_u16(&mut cursor)?;
                let name_and_type_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::Methodref { class_index, name_and_type_index });
                i += 1;
            }
            11 => {
                let class_index = read_u16(&mut cursor)?;
                let name_and_type_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::InterfaceMethodref { class_index, name_and_type_index });
                i += 1;
            }
            12 => {
                let name_index = read_u16(&mut cursor)?;
                let descriptor_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::NameAndType { name_index, descriptor_index });
                i += 1;
            }
            15 => {
                let reference_kind = read_u8(&mut cursor)?;
                let reference_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::MethodHandle { reference_kind, reference_index });
                i += 1;
            }
            16 => {
                let descriptor_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::MethodType { descriptor_index });
                i += 1;
            }
            18 => {
                let bootstrap_method_attr_index = read_u16(&mut cursor)?;
                let name_and_type_index = read_u16(&mut cursor)?;
                constant_pool.push(JavaConstant::InvokeDynamic { bootstrap_method_attr_index, name_and_type_index });
                i += 1;
            }
            _ => {
                return None;
            }
        }
    }

    let _access_flags = read_u16(&mut cursor)?;
    let this_class_idx = read_u16(&mut cursor)?;
    let super_class_idx = read_u16(&mut cursor)?;

    let this_class_name = resolve_class_name(&constant_pool, this_class_idx).unwrap_or_default();
    let super_class_name = resolve_class_name(&constant_pool, super_class_idx).unwrap_or_default();

    // Interfaces
    let iface_count = read_u16(&mut cursor)? as usize;
    let mut interfaces = Vec::with_capacity(iface_count);
    for _ in 0..iface_count {
        let if_idx = read_u16(&mut cursor)?;
        if let Some(if_name) = resolve_class_name(&constant_pool, if_idx) {
            interfaces.push(if_name);
        }
    }

    // Fields
    let field_count = read_u16(&mut cursor)? as usize;
    for _ in 0..field_count {
        let _f_flags = read_u16(&mut cursor)?;
        let _f_name = read_u16(&mut cursor)?;
        let _f_desc = read_u16(&mut cursor)?;
        let attr_count = read_u16(&mut cursor)? as usize;
        for _ in 0..attr_count {
            let _a_name = read_u16(&mut cursor)?;
            let a_len = read_u32(&mut cursor)? as u64;
            let cur = cursor.position();
            cursor.set_position(cur + a_len);
        }
    }

    // Methods
    let method_count = read_u16(&mut cursor)? as usize;
    let mut methods = Vec::with_capacity(method_count);
    for _ in 0..method_count {
        let m_flags = read_u16(&mut cursor)?;
        let m_name_idx = read_u16(&mut cursor)?;
        let m_desc_idx = read_u16(&mut cursor)?;
        let m_name = resolve_utf8(&constant_pool, m_name_idx).unwrap_or_default();
        let m_desc = resolve_utf8(&constant_pool, m_desc_idx).unwrap_or_default();

        let mut code_bytes = None;
        let mut referenced_strings = Vec::new();
        let mut referenced_bukkit_methods = Vec::new();

        let attr_count = read_u16(&mut cursor)? as usize;
        for _ in 0..attr_count {
            let a_name_idx = read_u16(&mut cursor)?;
            let a_len = read_u32(&mut cursor)? as u64;
            let a_name = resolve_utf8(&constant_pool, a_name_idx).unwrap_or_default();

            if a_name == "Code" {
                let _max_stack = read_u16(&mut cursor)?;
                let _max_locals = read_u16(&mut cursor)?;
                let code_len = read_u32(&mut cursor)? as usize;
                let pos = cursor.position() as usize;
                if pos + code_len <= bytes.len() {
                    let code = bytes[pos..pos + code_len].to_vec();
                    cursor.set_position((pos + code_len) as u64);

                    // Scan bytecode for ldc / invokevirtual to Bukkit APIs
                    scan_method_bytecode(
                        &code,
                        &constant_pool,
                        &mut referenced_strings,
                        &mut referenced_bukkit_methods,
                    );
                    code_bytes = Some(code);
                }

                // Exception table
                let exc_len = read_u16(&mut cursor)? as usize;
                cursor.set_position(cursor.position() + (exc_len as u64) * 8);

                // Code sub-attributes
                let sub_attrs = read_u16(&mut cursor)? as usize;
                for _ in 0..sub_attrs {
                    let _ = read_u16(&mut cursor)?;
                    let sub_len = read_u32(&mut cursor)? as u64;
                    cursor.set_position(cursor.position() + sub_len);
                }
            } else {
                cursor.set_position(cursor.position() + a_len);
            }
        }

        methods.push(JavaMethod {
            access_flags: m_flags,
            name: m_name,
            descriptor: m_desc,
            code_bytecode: code_bytes,
            referenced_strings,
            referenced_bukkit_methods,
        });
    }

    // Collect all constant strings
    let mut constant_strings = Vec::new();
    for c in &constant_pool {
        if let JavaConstant::String { string_index } = c {
            if let Some(s) = resolve_utf8(&constant_pool, *string_index) {
                constant_strings.push(s);
            }
        }
    }

    Some(JavaClassFile {
        this_class_name,
        super_class_name,
        interfaces,
        methods,
        constant_strings,
    })
}

fn scan_method_bytecode(
    code: &[u8],
    cp: &[JavaConstant],
    strings: &mut Vec<String>,
    bukkit_calls: &mut Vec<String>,
) {
    let mut i = 0;
    while i < code.len() {
        let op = code[i];
        match op {
            // ldc (18)
            18 => {
                if i + 1 < code.len() {
                    let idx = code[i + 1] as u16;
                    if let Some(s) = resolve_string(cp, idx) {
                        strings.push(s);
                    }
                }
                i += 2;
            }
            // ldc_w (19)
            19 => {
                if i + 2 < code.len() {
                    let idx = u16::from_be_bytes([code[i + 1], code[i + 2]]);
                    if let Some(s) = resolve_string(cp, idx) {
                        strings.push(s);
                    }
                }
                i += 3;
            }
            // invokevirtual (182), invokespecial (183), invokestatic (184), invokeinterface (185)
            182 | 183 | 184 | 185 => {
                if i + 2 < code.len() {
                    let m_idx = u16::from_be_bytes([code[i + 1], code[i + 2]]);
                    if let Some(call_name) = resolve_method_call(cp, m_idx) {
                        if call_name.contains("bukkit") || call_name.contains("spigot") || call_name.contains("paper") {
                            bukkit_calls.push(call_name);
                        }
                    }
                }
                i += if op == 185 { 5 } else { 3 };
            }
            _ => {
                i += 1;
            }
        }
    }
}

fn resolve_class_name(cp: &[JavaConstant], index: u16) -> Option<String> {
    match cp.get(index as usize)? {
        JavaConstant::Class { name_index } => resolve_utf8(cp, *name_index),
        _ => None,
    }
}

fn resolve_string(cp: &[JavaConstant], index: u16) -> Option<String> {
    match cp.get(index as usize)? {
        JavaConstant::String { string_index } => resolve_utf8(cp, *string_index),
        JavaConstant::Utf8(s) => Some(s.clone()),
        _ => None,
    }
}

fn resolve_utf8(cp: &[JavaConstant], index: u16) -> Option<String> {
    match cp.get(index as usize)? {
        JavaConstant::Utf8(s) => Some(s.clone()),
        _ => None,
    }
}

fn resolve_method_call(cp: &[JavaConstant], index: u16) -> Option<String> {
    match cp.get(index as usize)? {
        JavaConstant::Methodref { class_index, name_and_type_index }
        | JavaConstant::InterfaceMethodref { class_index, name_and_type_index } => {
            let class_name = resolve_class_name(cp, *class_index).unwrap_or_default();
            if let Some(JavaConstant::NameAndType { name_index, descriptor_index: _ }) = cp.get(*name_and_type_index as usize) {
                let method_name = resolve_utf8(cp, *name_index).unwrap_or_default();
                return Some(format!("{}.{}", class_name, method_name));
            }
            Some(class_name)
        }
        _ => None,
    }
}

fn read_u8(cursor: &mut Cursor<&[u8]>) -> Option<u8> {
    let mut b = [0u8; 1];
    std::io::Read::read_exact(cursor, &mut b).ok()?;
    Some(b[0])
}

fn read_u16(cursor: &mut Cursor<&[u8]>) -> Option<u16> {
    let mut b = [0u8; 2];
    std::io::Read::read_exact(cursor, &mut b).ok()?;
    Some(u16::from_be_bytes(b))
}

fn read_u32(cursor: &mut Cursor<&[u8]>) -> Option<u32> {
    let mut b = [0u8; 4];
    std::io::Read::read_exact(cursor, &mut b).ok()?;
    Some(u32::from_be_bytes(b))
}

fn read_u64(cursor: &mut Cursor<&[u8]>) -> Option<u64> {
    let mut b = [0u8; 8];
    std::io::Read::read_exact(cursor, &mut b).ok()?;
    Some(u64::from_be_bytes(b))
}
