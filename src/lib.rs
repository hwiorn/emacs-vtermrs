use emacs::{defun, Env, Result, Value};
use std::sync::Arc;
use parking_lot::RwLock;
use std::ffi::c_void;

mod backend;
mod io;
mod renderer;
mod term;
mod utils;

use crate::term::Term;
use crate::backend::libvterm::LibvtermBackend;
use crate::backend::VtBackend;

emacs::plugin_is_GPL_compatible!();

// Emacs User Pointer type for Term
type TermHandle = Arc<RwLock<Term>>;

unsafe extern "C" fn term_finalizer(ptr: *mut c_void) {
    unsafe {
        let _ = Box::from_raw(ptr as *mut TermHandle);
    }
}

#[emacs::module(name = "vterm", separator = "--")]
fn init(env: &Env) -> Result<()> {
    env.provide("vterm-module")?;
    Ok(())
}

#[defun]
fn new(env: &Env, rows: i64, cols: i64) -> Result<Value<'_>> {
    let rows = rows as u16;
    let cols = cols as u16;

    // Select backend based on features or configuration
    // Using system libvterm as requested
    let backend = Box::new(LibvtermBackend::new(rows, cols)?);
    
    let term = Term::new(backend, rows, cols);
    let handle = Arc::new(RwLock::new(term));
    
    let boxed_handle = Box::new(handle);

    // Return as user-ptr
    unsafe {
        env.make_user_ptr(Some(term_finalizer), Box::into_raw(boxed_handle) as *mut c_void)
    }
}

#[defun]
fn update<'a>(env: &'a Env, term_handle: Value<'a>) -> Result<Value<'a>> {
    let ptr = term_handle.get_user_ptr()?;
    let handle = unsafe { &*(ptr as *mut TermHandle) };
    let term = handle.read();
    
    let mut backend = term.backend.write();
    let damage = backend.get_damage();
    
    if damage.start_row < damage.end_row || damage.is_full_redraw {
        let mut rb = term.render_buffer.lock();
        rb.clear();
        
        let start = if damage.is_full_redraw { 0 } else { damage.start_row };
        let end = if damage.is_full_redraw { term.height } else { damage.end_row };
        
        for row in start..end {
            rb.render_row(&**backend, row, term.width);
        }
        
        rb.flush_to_emacs(env)?;
        backend.clear_damage();
    }
    
    env.intern("nil")
}

#[defun]
fn write_input<'a>(env: &'a Env, term_handle: Value<'a>, input: String) -> Result<Value<'a>> {
    let ptr = term_handle.get_user_ptr()?;
    let handle = unsafe { &*(ptr as *mut TermHandle) };
    let term = handle.read();
    
    term.write_input(input.as_bytes())?;
    
    env.intern("nil")
}

// --- Stubs for other functions required by vterm.el ---

#[defun]
fn redraw<'a>(env: &'a Env, _term_handle: Value<'a>) -> Result<Value<'a>> {
    // Force full redraw
    env.intern("nil")
}

#[defun]
fn set_size<'a>(env: &'a Env, term_handle: Value<'a>, rows: i64, cols: i64) -> Result<Value<'a>> {
    let ptr = term_handle.get_user_ptr()?;
    let handle = unsafe { &*(ptr as *mut TermHandle) };
    let mut term = handle.write();
    
    term.resize(rows as u16, cols as u16)?;
    
    env.intern("nil")
}

#[defun]
fn set_pty_name(_env: &Env, _term_handle: Value<'_>, _name: String) -> Result<()> {
    Ok(())
}

#[defun]
fn get_pwd_raw<'a>(env: &'a Env, _term_handle: Value<'a>) -> Result<Value<'a>> {
    env.intern("nil")
}

#[defun]
fn reset_point(_env: &Env, _term_handle: Value<'_>) -> Result<()> {
    Ok(())
}

#[defun]
fn get_icrnl(_env: &Env, _term_handle: Value<'_>) -> Result<bool> {
    Ok(true)
}
