# Changed copies of eframe 0.33.3 and glutin 0.32.3

Only the parts marked "Lamha" are changed, so that PCs with older graphics drivers
(OpenGL 2.1 to 3.1 without core profiles, like Intel HD on Windows 7) get a window:

- eframe `src/native/glow_integration.rs`: when OpenGL 3.3 core fails, try OpenGL 3.0, 2.1
  and 2.0 (compatibility) before OpenGL ES, and report every error.
- glutin `src/api/wgl/context.rs`: no profile attribute below OpenGL 3.2 (drivers without
  WGL_ARB_create_context_profile refuse it), and for OpenGL below 3.0 fall back to the classic
  `wglCreateContext` when the ARB call fails.
