# UsagePulse Android R8 rules. Unused code is removed, but names are kept: error texts and the
# diagnostic log show class names, and the source is public anyway.
-dontobfuscate
-keepattributes *Annotation*,InnerClasses,Signature
-dontwarn okio.**
