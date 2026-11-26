"""Compile and check palette-aware minification on a hidden real GL context."""
import argparse
import json
import os
from pathlib import Path
import platform
import subprocess
import sys

def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--cc',required=True)
    parser.add_argument('--sdl-include',required=True)
    parser.add_argument('--sdl-library',required=True)
    parser.add_argument('--output',required=True)
    parser.add_argument('--debug-tools',action='store_true',help='build with the debug tools (present ring) compiled in')
    parser.add_argument('--fixture',type=Path)
    parser.add_argument('--build-only',action='store_true',
                        help='build the probe without starting a GL context')
    parser.add_argument('--optimization',choices=['0','1','2','3'],default='1')
    parser.add_argument('--hd-pack', action='store_true')
    parser.add_argument('--cxx')
    parser.add_argument('--webp-include')
    parser.add_argument('--webp-decoder')
    parser.add_argument('--argument', action='append', default=[])
    # The same fixture on sgl (the sdl_gpu renderer): glslang + SPIRV-Cross
    # headers and static libraries, ';'-separated; runs with PSX_GL_IMPL=sgl.
    parser.add_argument('--sgl-include')
    parser.add_argument('--sgl-library')
    args=parser.parse_args()
    fw=Path(__file__).resolve().parents[2]
    out=Path(args.output).resolve(); out.mkdir(parents=True,exist_ok=True)
    receipt=[]
    def run(command,environment=None):
        command=[str(x) for x in command]
        env=os.environ.copy()
        if environment: env.update(environment)
        r=subprocess.run(command,cwd=out,capture_output=True,text=True,encoding='utf-8',errors='replace',env=env)
        receipt.append(dict(cmd=command,env=environment,exit=r.returncode,stdout=r.stdout,stderr=r.stderr))
        (out/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n',encoding='utf-8')
        print(r.stdout,r.stderr[-4000:],flush=True)
        if r.returncode: raise subprocess.CalledProcessError(r.returncode,command)
    flags=['-std=gnu11','-O'+args.optimization,'-DPSX_SDL3=1',*([] if args.debug_tools else ['-DPSX_NO_DEBUG_TOOLS=1']),
           '-ffunction-sections','-fdata-sections','-I',fw/'runtime/include','-I',fw/'runtime/src']
    for include in args.sdl_include.split(';'):
        if include: flags+=['-I',include]
    if args.sgl_library:
        if not args.cxx or not args.sgl_include: parser.error('--sgl-library requires --cxx and --sgl-include')
        flags.append('-DPSX_HAVE_SGL=1')
    sources=[('probe',args.fixture.resolve() if args.fixture else fw/'runtime/tests/test_gl_texture_filter.c'),
             ('sw',fw/'runtime/src/gpu_sw_renderer.c'),('fi',fw/'runtime/src/frame_interpolation.c'),
             ('rp',fw/'runtime/src/render_pass_plan.c')]
    if (fw/'runtime/src/psx_openxr.c').exists():
        sources.append(('xr',fw/'runtime/src/psx_openxr.c'))
    if (fw/'runtime/src/render_thread.c').exists():
        sources.append(('rth',fw/'runtime/src/render_thread.c'))
    if (fw/'runtime/src/present_thread.c').exists():
        sources.append(('pth',fw/'runtime/src/present_thread.c'))
    if (fw/'runtime/src/frame_gen.c').exists():
        sources.append(('fg',fw/'runtime/src/frame_gen.c'))
    objects=[]
    # The renderer calls the in-game overlay hook (host_overlay.c) at present.
    if (fw/'runtime/src' / "host_overlay.c").exists():
        sources.append(("hov", fw/'runtime/src' / "host_overlay.c"))
    if args.sgl_library:
        sources+=[('sgl_gl',fw/'runtime/src/sgl/sgl_gl.c'),('sgl_gpu',fw/'runtime/src/sgl/sgl_gpu.c')]
    for name,source in sources:
        obj=out/(name+'.o'); run([args.cc,*flags,'-c',source,'-o',obj]); objects.append(obj)
    if args.sgl_library:
        cppflags=[arg if arg!='-std=gnu11' else '-std=c++17' for arg in flags]
        for include in args.sgl_include.split(';'):
            if include: cppflags+=['-I',include]
        obj=out/'sgl_shader.o'
        run([args.cxx,*cppflags,'-c',fw/'runtime/src/sgl/sgl_shader.cpp','-o',obj]); objects.append(obj)
    if args.hd_pack:
        if not args.cxx: parser.error('--hd-pack requires --cxx')
        if not args.webp_include or not args.webp_decoder:
            parser.error('--hd-pack requires --webp-include and --webp-decoder')
        cppflags=[arg if arg!='-std=gnu11' else '-std=c++17' for arg in flags]
        cppflags+=['-I',args.webp_include]
        for name in ('gpu_hd_textures','hd_texture_pack','duckstation_texture_pack','texture_image_decode'):
            obj=out/(name+'.o')
            run([args.cxx,*cppflags,'-c',fw/'runtime/src'/(name+'.cpp'),'-o',obj])
            objects.append(obj)
        objects.append(args.webp_decoder)
    exe=out/('filter.exe' if platform.system()=='Windows' else 'filter')
    libraries=['-lm']
    if platform.system()=='Windows':
        libraries+=['-static','-lopengl32']+['-l'+x for x in ('kernel32','user32','gdi32','winmm','imm32',
            'ole32','oleaut32','version','uuid','advapi32','setupapi','shell32','dinput8')]
    elif platform.system()=='Darwin':
        from run_gl_scale_invariance import MAC_FRAMEWORKS
        for framework in MAC_FRAMEWORKS: libraries+=['-framework',framework]
        libraries+=['-liconv','-Wl,-dead_strip']
    else: libraries+=['-lGL','-ldl','-lpthread']
    if platform.system()!='Darwin': libraries+=['-Wl,--gc-sections']
    sgl_libraries=[x for x in (args.sgl_library or '').split(';') if x]
    linker=args.cxx if args.hd_pack or sgl_libraries else args.cc
    run([linker,*objects,args.sdl_library,*sgl_libraries,'-o',exe,*libraries])
    if not args.build_only:
        arguments=list(args.argument)
        if args.hd_pack:
            pack=out/'pack'; (pack/'replacements').mkdir(parents=True,exist_ok=True)
            (pack/'beetle'/'demo-texture-replacements').mkdir(parents=True,exist_ok=True)
            (pack/'beetle-other'/'demo-texture-replacements').mkdir(parents=True,exist_ok=True)
            arguments=[pack]
        impl={'PSX_GL_IMPL':'sgl'} if sgl_libraries else {}
        run([exe,*arguments],{**impl,'PSX_GL_HIRES_WINDOW':'0'} if args.hd_pack else impl or None)
        if args.hd_pack: run([exe,*arguments],{**impl,'PSX_GL_HIRES_WINDOW':'1'})
        if args.hd_pack: run([exe,'--native-baseline'],{**impl,'PSX_GL_HIRES_WINDOW':'1'})
    return 0

if __name__=='__main__':
    try: sys.exit(main())
    except subprocess.CalledProcessError as exc: sys.exit(exc.returncode)
