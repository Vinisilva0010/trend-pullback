//! Receipt chain of trend-pullback's long-tail signals, on Solana devnet.
//!
//! A book belongs to one authority. Each receipt is its own account at the
//! address derived from the book and the receipt number, holding the
//! SHA-256 of the receipt's text, the hash of the receipt before it, its
//! kind and the slot and time Solana recorded it. The program accepts
//! receipt `n` only when the book is at `n - 1` and `prev` is the hash of
//! receipt `n - 1`: a receipt cannot be skipped, replaced or added out of
//! order, and the time of each one comes from the chain, not from the
//! sender.

use anchor_lang::prelude::*;

declare_id!("GpPtpm2ZTHeAqMBTM4UVK1bKCnj5ETEoD97gr6UBdmcq");

/// Receipt kinds.
pub const KIND_SIGNAL: u8 = 0;
pub const KIND_EXIT: u8 = 1;
pub const KIND_SCAN: u8 = 2;

#[program]
pub mod tp_receipts {
    use super::*;

    /// Opens a book named `name` (16 bytes, zero-padded) for the signer.
    pub fn init_book(ctx: Context<InitBook>, name: [u8; 16]) -> Result<()> {
        let book = &mut ctx.accounts.book;
        book.authority = ctx.accounts.authority.key();
        book.name = name;
        book.count = 0;
        book.last_hash = [0u8; 32];
        book.bump = ctx.bumps.book;
        Ok(())
    }

    /// Records receipt `n` of the book.
    pub fn record(
        ctx: Context<Record>,
        n: u64,
        prev: [u8; 32],
        hash: [u8; 32],
        kind: u8,
    ) -> Result<()> {
        let book = &mut ctx.accounts.book;
        let expected = book.count.checked_add(1).ok_or(ReceiptError::Overflow)?;
        require!(n == expected, ReceiptError::WrongNumber);
        require!(prev == book.last_hash, ReceiptError::WrongPrev);
        require!(kind <= KIND_SCAN, ReceiptError::BadKind);
        require!(hash != [0u8; 32], ReceiptError::EmptyHash);
        let clock = Clock::get()?;
        let receipt = &mut ctx.accounts.receipt;
        receipt.book = book.key();
        receipt.n = n;
        receipt.prev = prev;
        receipt.hash = hash;
        receipt.kind = kind;
        receipt.slot = clock.slot;
        receipt.unix_time = clock.unix_timestamp;
        receipt.bump = ctx.bumps.receipt;
        book.count = n;
        book.last_hash = hash;
        Ok(())
    }
}

#[derive(Accounts)]
#[instruction(name: [u8; 16])]
pub struct InitBook<'info> {
    #[account(
        init,
        payer = authority,
        space = 8 + Book::INIT_SPACE,
        seeds = [b"book", authority.key().as_ref(), name.as_ref()],
        bump
    )]
    pub book: Account<'info, Book>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[derive(Accounts)]
#[instruction(n: u64)]
pub struct Record<'info> {
    #[account(
        mut,
        has_one = authority,
        seeds = [b"book", authority.key().as_ref(), book.name.as_ref()],
        bump = book.bump
    )]
    pub book: Account<'info, Book>,
    #[account(
        init,
        payer = authority,
        space = 8 + Receipt::INIT_SPACE,
        seeds = [b"receipt", book.key().as_ref(), n.to_le_bytes().as_ref()],
        bump
    )]
    pub receipt: Account<'info, Receipt>,
    #[account(mut)]
    pub authority: Signer<'info>,
    pub system_program: Program<'info, System>,
}

#[account]
#[derive(InitSpace)]
pub struct Book {
    pub authority: Pubkey,
    pub name: [u8; 16],
    /// Receipts recorded so far (the number of the last one).
    pub count: u64,
    /// Hash of the last receipt (zeros before the first).
    pub last_hash: [u8; 32],
    pub bump: u8,
}

#[account]
#[derive(InitSpace)]
pub struct Receipt {
    pub book: Pubkey,
    pub n: u64,
    pub prev: [u8; 32],
    pub hash: [u8; 32],
    pub kind: u8,
    pub slot: u64,
    pub unix_time: i64,
    pub bump: u8,
}

#[error_code]
pub enum ReceiptError {
    #[msg("receipt number is not the next one of the book")]
    WrongNumber,
    #[msg("prev is not the hash of the last receipt of the book")]
    WrongPrev,
    #[msg("unknown receipt kind")]
    BadKind,
    #[msg("empty hash")]
    EmptyHash,
    #[msg("receipt counter overflow")]
    Overflow,
}
