//! Tests for CSI cursor positioning in libvtermrs backend
//! Verifies CUP, REP, ECH and related sequences

#![allow(dead_code)]

#[cfg(test)]
#[cfg(feature = "backend-libvtermrs")]
mod cup_test {
    use crate::backend::libvtermrs::LibvtermrsBackend;
    use crate::backend::VtBackend;
    use crate::event::create_event_channel;

    fn cells_to_string(backend: &LibvtermrsBackend, row: u16, cols: usize) -> String {
        let row_cells = backend.get_screen_line(row);
        row_cells
            .iter()
            .take(cols)
            .map(|c| if c.char_count == 0 { ' ' } else { c.chars[0] })
            .collect()
    }

    #[test]
    fn test_cup_positioning() {
        let mut backend = LibvtermrsBackend::new(24, 80).unwrap();
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let data = b"\x1b[1;1H\x1b[2JHELLO\x1b[1;20HWORLD\x1b[1;40HTEST";
        backend.process_input(data).unwrap();

        let line = cells_to_string(&backend, 0, 50);
        let trimmed = line.trim_end();
        eprintln!("Row 0: '{}'", trimmed);

        assert_eq!(&trimmed[0..5], "HELLO", "HELLO at col 0-4");
        assert_eq!(&trimmed[19..24], "WORLD", "WORLD at col 19-23");
        assert_eq!(&trimmed[39..43], "TEST", "TEST at col 39-42");
    }

    #[test]
    fn test_cup_htop_like() {
        let mut backend = LibvtermrsBackend::new(24, 100).unwrap();
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let mut data = Vec::new();
        data.extend_from_slice(b"\x1b[1;1H\x1b[2J");
        data.extend_from_slice(b"\x1b[1;1H");
        data.extend_from_slice(b"    0[||||         10.0%]");
        data.extend_from_slice(b"\x1b[1;26H");
        data.extend_from_slice(b"   4[|||            5.0%]");
        data.extend_from_slice(b"\x1b[1;51H");
        data.extend_from_slice(b"   7[||             3.0%]");
        data.extend_from_slice(b"\x1b[1;76H");
        data.extend_from_slice(b"  11[|              1.0%]");

        backend.process_input(&data).unwrap();

        let line = cells_to_string(&backend, 0, 100);
        let trimmed = line.trim_end();
        eprintln!("htop-like row: '{}'", trimmed);

        let row0 = backend.get_screen_line(0);
        assert_eq!(row0[4].chars[0], '0', "CPU 0 at col 4");
        assert_eq!(row0[28].chars[0], '4', "CPU 4 at col 28");
        assert_eq!(row0[53].chars[0], '7', "CPU 7 at col 53");
        assert_eq!(row0[77].chars[0], '1', "CPU 11 first digit at col 77");
        assert_eq!(row0[78].chars[0], '1', "CPU 11 second digit at col 78");
    }

    #[test]
    fn test_rep_sequence() {
        let mut backend = LibvtermrsBackend::new(24, 80).unwrap();
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let data = b"\x1b[1;1H\x1b[2JX\x1b[5b";
        backend.process_input(data).unwrap();

        let line = cells_to_string(&backend, 0, 10);
        eprintln!("REP test: '{}'", line);

        let row0 = backend.get_screen_line(0);
        for i in 0..6 {
            assert_eq!(row0[i].chars[0], 'X', "X at col {}", i);
        }
        assert!(
            row0[6].char_count == 0 || row0[6].chars[0] == ' ',
            "Space at col 6"
        );
    }

    #[test]
    fn test_ech_sequence() {
        let mut backend = LibvtermrsBackend::new(24, 80).unwrap();
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let data = b"\x1b[1;1H\x1b[2JABCDEFGH\x1b[1;4H\x1b[3X";
        backend.process_input(data).unwrap();

        let line = cells_to_string(&backend, 0, 10);
        eprintln!("ECH test: '{}'", line);

        let row0 = backend.get_screen_line(0);
        assert_eq!(row0[0].chars[0], 'A');
        assert_eq!(row0[1].chars[0], 'B');
        assert_eq!(row0[2].chars[0], 'C');
        for i in 3..6 {
            assert!(
                row0[i].char_count == 0 || row0[i].chars[0] == ' ',
                "Col {} should be erased",
                i
            );
        }
        assert_eq!(row0[6].chars[0], 'G');
        assert_eq!(row0[7].chars[0], 'H');
    }

    #[test]
    fn test_sgr_with_cup() {
        let mut backend = LibvtermrsBackend::new(24, 80).unwrap();
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let mut data = Vec::new();
        data.extend_from_slice(b"\x1b[1;1H\x1b[2J");
        data.extend_from_slice(b"\x1b[1;1H\x1b[31mAAA\x1b[0m");
        data.extend_from_slice(b"\x1b[1;10H\x1b[32mBBB\x1b[0m");
        data.extend_from_slice(b"\x1b[1;20HCCC");

        backend.process_input(&data).unwrap();

        let line = cells_to_string(&backend, 0, 25);
        eprintln!("SGR+CUP test: '{}'", line);

        let row0 = backend.get_screen_line(0);
        assert_eq!(row0[0].chars[0], 'A', "A at col 0");
        assert_eq!(row0[1].chars[0], 'A', "A at col 1");
        assert_eq!(row0[2].chars[0], 'A', "A at col 2");
        assert_eq!(row0[9].chars[0], 'B', "B at col 9");
        assert_eq!(row0[10].chars[0], 'B', "B at col 10");
        assert_eq!(row0[11].chars[0], 'B', "B at col 11");
        assert_eq!(row0[19].chars[0], 'C', "C at col 19");
    }

    #[test]
    fn test_htop_real_output() {
        // Actual htop CPU bar output captured from htop
        let mut backend = LibvtermrsBackend::new(24, 100).unwrap();
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        // htop init: alt screen + clear
        let mut data: Vec<u8> = Vec::new();
        data.extend_from_slice(b"\x1b[?1049h"); // alt screen
        data.extend_from_slice(b"\x1b[1;24r"); // scroll region
        data.extend_from_slice(b"\x1b(B"); // SCS G0 ASCII
        data.extend_from_slice(b"\x1b[m"); // SGR reset
        data.extend_from_slice(b"\x1b[4l"); // reset insert mode
        data.extend_from_slice(b"\x1b[?7h"); // autowrap
        data.extend_from_slice(b"\x1b[H\x1b[2J"); // home + clear

        // CPU 0 bar on row 2 (VPA)
        data.extend_from_slice(b"\x1b[2d"); // VPA: row 2
        data.extend_from_slice(b"  "); // 2 spaces
        data.extend_from_slice(b"\x1b[36m"); // cyan
        data.extend_from_slice(b"  0"); // spaces + CPU num
        data.extend_from_slice(b"\x1b[39m"); // default fg
        data.extend_from_slice(b"\x1b(B"); // SCS G0
        data.extend_from_slice(b"\x1b[0;1m"); // reset+bold
        data.extend_from_slice(b"["); // opening bracket
        data.extend_from_slice(b"\x1b(B"); // SCS G0
        data.extend_from_slice(b"\x1b[0m"); // reset
        data.extend_from_slice(b"\x1b[31m"); // red
        data.extend_from_slice(b"||"); // bars
        data.extend_from_slice(b"\x1b(B"); // SCS G0
        data.extend_from_slice(b"\x1b[0;1m"); // reset+bold
        data.extend_from_slice(b"\x1b[90m"); // gray
        data.extend_from_slice(b"      10.0%"); // percentage
        data.extend_from_slice(b"\x1b[39m"); // default fg
        data.extend_from_slice(b"]"); // closing bracket

        // Gap + CPU 4
        data.extend_from_slice(b"\x1b(B"); // SCS G0
        data.extend_from_slice(b"\x1b[m"); // reset
        data.extend_from_slice(b" "); // separator space
        data.extend_from_slice(b"\x1b[36m"); // cyan
        data.extend_from_slice(b"  4"); // CPU 4
        data.extend_from_slice(b"\x1b[39m"); // default fg
        data.extend_from_slice(b"\x1b(B"); // SCS G0
        data.extend_from_slice(b"\x1b[0;1m"); // reset+bold
        data.extend_from_slice(b"["); // bracket
        data.extend_from_slice(b"\x1b(B"); // SCS G0
        data.extend_from_slice(b"\x1b[0m"); // reset
        data.extend_from_slice(b"\x1b[32m"); // green
        data.extend_from_slice(b"||||"); // bars
        data.extend_from_slice(b"\x1b[31m"); // red
        data.extend_from_slice(b"|||"); // bars
        data.extend_from_slice(b"\x1b(B"); // SCS G0
        data.extend_from_slice(b"\x1b[0;1m"); // reset+bold
        data.extend_from_slice(b"\x1b[90m"); // gray
        data.extend_from_slice(b" 45.5%"); // percentage
        data.extend_from_slice(b"\x1b[39m"); // default fg
        data.extend_from_slice(b"]"); // closing bracket

        backend.process_input(&data).unwrap();

        // Check row 1 (0-indexed, VPA row 2 = index 1)
        let line = cells_to_string(&backend, 1, 50);
        let trimmed = line.trim_end();
        eprintln!("htop real row 1: '{}'", trimmed);

        let row = backend.get_screen_line(1);
        // Expected: "    0[||      10.0%]   4[|||||||  45.5%]"
        // Cols 0-1: spaces
        // Cols 2-4: "  0"
        assert_eq!(row[4].chars[0], '0', "CPU 0 number at col 4");
        assert_eq!(row[5].chars[0], '[', "Opening bracket at col 5");
        assert_eq!(row[6].chars[0], '|', "Bar at col 6");
        assert_eq!(row[7].chars[0], '|', "Bar at col 7");
        // After CPU 0 ']' + space, CPU 4 starts
        // CPU 0 = "    0[||      10.0%]" = 20 chars
        // gap = " " = 1 char
        // CPU 4 starts at col 21
        assert!(
            trimmed.contains("  4["),
            "Should contain CPU 4 number, got '{}'",
            trimmed
        );
    }

    #[test]
    fn test_htop_bar_with_sgr() {
        let mut backend = LibvtermrsBackend::new(24, 100).unwrap();
        let event_channel = create_event_channel();
        backend.set_event_sender(event_channel.sender());

        let mut data = Vec::new();
        data.extend_from_slice(b"\x1b[1;1H\x1b[2J");
        // Simulate htop CPU bar with SGR changes
        data.extend_from_slice(b"\x1b[1;1H");
        data.extend_from_slice(b"\x1b[38;2;0;224;224m"); // cyan fg
        data.extend_from_slice(b"    0");
        data.extend_from_slice(b"\x1b[1m"); // bold
        data.extend_from_slice(b"[");
        data.extend_from_slice(b"\x1b[0m"); // reset
        data.extend_from_slice(b"\x1b[38;2;0;224;0m"); // green fg
        data.extend_from_slice(b"|||||");
        data.extend_from_slice(b"\x1b[38;2;224;0;0m"); // red fg
        data.extend_from_slice(b"|||");
        data.extend_from_slice(b"\x1b[38;2;95;95;95m"); // gray fg
        data.extend_from_slice(b"     38.6%");
        data.extend_from_slice(b"\x1b[0m");
        data.extend_from_slice(b"]");

        backend.process_input(&data).unwrap();

        let line = cells_to_string(&backend, 0, 30);
        let trimmed = line.trim_end();
        eprintln!("htop bar: '{}'", trimmed);

        assert_eq!(&trimmed[0..5], "    0", "Leading spaces + CPU number");
        assert_eq!(&trimmed[5..6], "[", "Opening bracket");
        assert!(trimmed.contains("38.6%"), "Contains percentage");
        assert!(trimmed.ends_with(']'), "Ends with bracket");
    }
}
