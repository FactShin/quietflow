# Writes THIRD_PARTY_NOTICES.md (in the app folder): the copyright notices and license texts of
# everything QuietFlow is built from or comes with, because those licenses ask for that.
#   - every Rust crate that `cargo metadata` lists (for all systems), with the license files
#     found in its package;
#   - whisper.cpp, the Whisper speech models, the fonts egui builds into the program, and the
#     runtime files the Windows installers put next to Whisper.
# Every installer carries the result next to LICENSE.md. Run this again whenever Cargo.lock changes:
#   powershell -NoProfile -ExecutionPolicy Bypass -File tools\make-notices.ps1
# The result is the same on every PC: sorted, no dates, and no folder names from this PC.
# Works with Windows PowerShell 5.1. Keep this file plain ASCII.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$outFile = Join-Path $root 'THIRD_PARTY_NOTICES.md'
$utf8 = New-Object System.Text.UTF8Encoding($false)
$utf8Strict = New-Object System.Text.UTF8Encoding($false, $true)
$sha256 = [System.Security.Cryptography.SHA256]::Create()

# Files next to a crate's Cargo.toml that hold its license (first) or other notices (second).
$licenseName = '^(LICEN[SC]E|COPYING|UNLICEN[SC]E)'
$noticeName = '^(NOTICE|COPYRIGHT)'
$notText = '\.(rs|toml|json|ya?ml|lock|sh|py|html?|png|svg|pdf)$'

# egui's fonts: their licenses are given in the fonts part of the file, straight from this crate.
$fontCrate = 'epaint_default_fonts'
$fontLicenseIds = @('OFL-1.1', 'LicenseRef-UFL-1.0')
$fontInfo = @{
  'Hack-Regular.ttf'      = @('Hack-Regular.txt', 'MIT License and Bitstream Vera License')
  'NotoEmoji-Regular.ttf' = @('OFL.txt', 'SIL Open Font License 1.1')
  'Ubuntu-Light.ttf'      = @('UFL.txt', 'Ubuntu Font Licence 1.0')
  'emoji-icon-font.ttf'   = @('emoji-icon-font-mit-license.txt', 'MIT License')
}

# ---------------------------------------------------------------- standard license texts
# Used for crates whose package declares a license but has no license file in it. {COPYRIGHT}
# becomes the line below; the crate's authors are listed next to the text.
$genericCopyright = 'Copyright (c) the authors of the crates listed above'
$Standard = @{}
$Standard['MIT'] = @'
MIT License

{COPYRIGHT}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
'@
$Standard['Apache-2.0'] = @'
                                 Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright [yyyy] [name of copyright owner]

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
'@
$Standard['BSD-2-Clause'] = @'
{COPYRIGHT}

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
'@
$Standard['BSD-3-Clause'] = @'
{COPYRIGHT}

Redistribution and use in source and binary forms, with or without modification,
are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its contributors
   may be used to endorse or promote products derived from this software
   without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR
ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES
(INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES;
LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON
ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE OF THIS
SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
'@
$Standard['ISC'] = @'
ISC License

{COPYRIGHT}

Permission to use, copy, modify, and/or distribute this software for
any purpose with or without fee is hereby granted, provided that the
above copyright notice and this permission notice appear in all copies.

THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL
WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED
WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE
AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL
DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR
PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS
ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF
THIS SOFTWARE.
'@
$Standard['Zlib'] = @'
zlib License

{COPYRIGHT}

This software is provided 'as-is', without any express or implied warranty. In no event will the authors be held liable for any damages arising from the use of this software.

Permission is granted to anyone to use this software for any purpose, including commercial applications, and to alter it and redistribute it freely, subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not claim that you wrote the original software. If you use this software in a product, an acknowledgment in the product documentation would be appreciated but is not required.

2. Altered source versions must be plainly marked as such, and must not be misrepresented as being the original software.

3. This notice may not be removed or altered from any source distribution.
'@
$Standard['Unicode-3.0'] = @'
UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

{COPYRIGHT}

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.
'@
$Standard['MPL-2.0'] = @'
Mozilla Public License Version 2.0
==================================

1. Definitions
--------------

1.1. "Contributor"
    means each individual or legal entity that creates, contributes to
    the creation of, or owns Covered Software.

1.2. "Contributor Version"
    means the combination of the Contributions of others (if any) used
    by a Contributor and that particular Contributor's Contribution.

1.3. "Contribution"
    means Covered Software of a particular Contributor.

1.4. "Covered Software"
    means Source Code Form to which the initial Contributor has attached
    the notice in Exhibit A, the Executable Form of such Source Code
    Form, and Modifications of such Source Code Form, in each case
    including portions thereof.

1.5. "Incompatible With Secondary Licenses"
    means

    (a) that the initial Contributor has attached the notice described
        in Exhibit B to the Covered Software; or

    (b) that the Covered Software was made available under the terms of
        version 1.1 or earlier of the License, but not also under the
        terms of a Secondary License.

1.6. "Executable Form"
    means any form of the work other than Source Code Form.

1.7. "Larger Work"
    means a work that combines Covered Software with other material, in
    a separate file or files, that is not Covered Software.

1.8. "License"
    means this document.

1.9. "Licensable"
    means having the right to grant, to the maximum extent possible,
    whether at the time of the initial grant or subsequently, any and
    all of the rights conveyed by this License.

1.10. "Modifications"
    means any of the following:

    (a) any file in Source Code Form that results from an addition to,
        deletion from, or modification of the contents of Covered
        Software; or

    (b) any new file in Source Code Form that contains any Covered
        Software.

1.11. "Patent Claims" of a Contributor
    means any patent claim(s), including without limitation, method,
    process, and apparatus claims, in any patent Licensable by such
    Contributor that would be infringed, but for the grant of the
    License, by the making, using, selling, offering for sale, having
    made, import, or transfer of either its Contributions or its
    Contributor Version.

1.12. "Secondary License"
    means either the GNU General Public License, Version 2.0, the GNU
    Lesser General Public License, Version 2.1, the GNU Affero General
    Public License, Version 3.0, or any later versions of those
    licenses.

1.13. "Source Code Form"
    means the form of the work preferred for making modifications.

1.14. "You" (or "Your")
    means an individual or a legal entity exercising rights under this
    License. For legal entities, "You" includes any entity that
    controls, is controlled by, or is under common control with You. For
    purposes of this definition, "control" means (a) the power, direct
    or indirect, to cause the direction or management of such entity,
    whether by contract or otherwise, or (b) ownership of more than
    fifty percent (50%) of the outstanding shares or beneficial
    ownership of such entity.

2. License Grants and Conditions
--------------------------------

2.1. Grants

Each Contributor hereby grants You a world-wide, royalty-free,
non-exclusive license:

(a) under intellectual property rights (other than patent or trademark)
    Licensable by such Contributor to use, reproduce, make available,
    modify, display, perform, distribute, and otherwise exploit its
    Contributions, either on an unmodified basis, with Modifications, or
    as part of a Larger Work; and

(b) under Patent Claims of such Contributor to make, use, sell, offer
    for sale, have made, import, and otherwise transfer either its
    Contributions or its Contributor Version.

2.2. Effective Date

The licenses granted in Section 2.1 with respect to any Contribution
become effective for each Contribution on the date the Contributor first
distributes such Contribution.

2.3. Limitations on Grant Scope

The licenses granted in this Section 2 are the only rights granted under
this License. No additional rights or licenses will be implied from the
distribution or licensing of Covered Software under this License.
Notwithstanding Section 2.1(b) above, no patent license is granted by a
Contributor:

(a) for any code that a Contributor has removed from Covered Software;
    or

(b) for infringements caused by: (i) Your and any other third party's
    modifications of Covered Software, or (ii) the combination of its
    Contributions with other software (except as part of its Contributor
    Version); or

(c) under Patent Claims infringed by Covered Software in the absence of
    its Contributions.

This License does not grant any rights in the trademarks, service marks,
or logos of any Contributor (except as may be necessary to comply with
the notice requirements in Section 3.4).

2.4. Subsequent Licenses

No Contributor makes additional grants as a result of Your choice to
distribute the Covered Software under a subsequent version of this
License (see Section 10.2) or under the terms of a Secondary License (if
permitted under the terms of Section 3.3).

2.5. Representation

Each Contributor represents that the Contributor believes its
Contributions are its original creation(s) or it has sufficient rights
to grant the rights to its Contributions conveyed by this License.

2.6. Fair Use

This License is not intended to limit any rights You have under
applicable copyright doctrines of fair use, fair dealing, or other
equivalents.

2.7. Conditions

Sections 3.1, 3.2, 3.3, and 3.4 are conditions of the licenses granted
in Section 2.1.

3. Responsibilities
-------------------

3.1. Distribution of Source Form

All distribution of Covered Software in Source Code Form, including any
Modifications that You create or to which You contribute, must be under
the terms of this License. You must inform recipients that the Source
Code Form of the Covered Software is governed by the terms of this
License, and how they can obtain a copy of this License. You may not
attempt to alter or restrict the recipients' rights in the Source Code
Form.

3.2. Distribution of Executable Form

If You distribute Covered Software in Executable Form then:

(a) such Covered Software must also be made available in Source Code
    Form, as described in Section 3.1, and You must inform recipients of
    the Executable Form how they can obtain a copy of such Source Code
    Form by reasonable means in a timely manner, at a charge no more
    than the cost of distribution to the recipient; and

(b) You may distribute such Executable Form under the terms of this
    License, or sublicense it under different terms, provided that the
    license for the Executable Form does not attempt to limit or alter
    the recipients' rights in the Source Code Form under this License.

3.3. Distribution of a Larger Work

You may create and distribute a Larger Work under terms of Your choice,
provided that You also comply with the requirements of this License for
the Covered Software. If the Larger Work is a combination of Covered
Software with a work governed by one or more Secondary Licenses, and the
Covered Software is not Incompatible With Secondary Licenses, this
License permits You to additionally distribute such Covered Software
under the terms of such Secondary License(s), so that the recipient of
the Larger Work may, at their option, further distribute the Covered
Software under the terms of either this License or such Secondary
License(s).

3.4. Notices

You may not remove or alter the substance of any license notices
(including copyright notices, patent notices, disclaimers of warranty,
or limitations of liability) contained within the Source Code Form of
the Covered Software, except that You may alter any license notices to
the extent required to remedy known factual inaccuracies.

3.5. Application of Additional Terms

You may choose to offer, and to charge a fee for, warranty, support,
indemnity or liability obligations to one or more recipients of Covered
Software. However, You may do so only on Your own behalf, and not on
behalf of any Contributor. You must make it absolutely clear that any
such warranty, support, indemnity, or liability obligation is offered by
You alone, and You hereby agree to indemnify every Contributor for any
liability incurred by such Contributor as a result of warranty, support,
indemnity or liability terms You offer. You may include additional
disclaimers of warranty and limitations of liability specific to any
jurisdiction.

4. Inability to Comply Due to Statute or Regulation
---------------------------------------------------

If it is impossible for You to comply with any of the terms of this
License with respect to some or all of the Covered Software due to
statute, judicial order, or regulation then You must: (a) comply with
the terms of this License to the maximum extent possible; and (b)
describe the limitations and the code they affect. Such description must
be placed in a text file included with all distributions of the Covered
Software under this License. Except to the extent prohibited by statute
or regulation, such description must be sufficiently detailed for a
recipient of ordinary skill to be able to understand it.

5. Termination
--------------

5.1. The rights granted under this License will terminate automatically
if You fail to comply with any of its terms. However, if You become
compliant, then the rights granted under this License from a particular
Contributor are reinstated (a) provisionally, unless and until such
Contributor explicitly and finally terminates Your grants, and (b) on an
ongoing basis, if such Contributor fails to notify You of the
non-compliance by some reasonable means prior to 60 days after You have
come back into compliance. Moreover, Your grants from a particular
Contributor are reinstated on an ongoing basis if such Contributor
notifies You of the non-compliance by some reasonable means, this is the
first time You have received notice of non-compliance with this License
from such Contributor, and You become compliant prior to 30 days after
Your receipt of the notice.

5.2. If You initiate litigation against any entity by asserting a patent
infringement claim (excluding declaratory judgment actions,
counter-claims, and cross-claims) alleging that a Contributor Version
directly or indirectly infringes any patent, then the rights granted to
You by any and all Contributors for the Covered Software under Section
2.1 of this License shall terminate.

5.3. In the event of termination under Sections 5.1 or 5.2 above, all
end user license agreements (excluding distributors and resellers) which
have been validly granted by You or Your distributors under this License
prior to termination shall survive termination.

************************************************************************
*                                                                      *
*  6. Disclaimer of Warranty                                           *
*  -------------------------                                           *
*                                                                      *
*  Covered Software is provided under this License on an "as is"       *
*  basis, without warranty of any kind, either expressed, implied, or  *
*  statutory, including, without limitation, warranties that the       *
*  Covered Software is free of defects, merchantable, fit for a        *
*  particular purpose or non-infringing. The entire risk as to the     *
*  quality and performance of the Covered Software is with You.        *
*  Should any Covered Software prove defective in any respect, You     *
*  (not any Contributor) assume the cost of any necessary servicing,   *
*  repair, or correction. This disclaimer of warranty constitutes an   *
*  essential part of this License. No use of any Covered Software is   *
*  authorized under this License except under this disclaimer.         *
*                                                                      *
************************************************************************

************************************************************************
*                                                                      *
*  7. Limitation of Liability                                          *
*  --------------------------                                          *
*                                                                      *
*  Under no circumstances and under no legal theory, whether tort      *
*  (including negligence), contract, or otherwise, shall any           *
*  Contributor, or anyone who distributes Covered Software as          *
*  permitted above, be liable to You for any direct, indirect,         *
*  special, incidental, or consequential damages of any character      *
*  including, without limitation, damages for lost profits, loss of    *
*  goodwill, work stoppage, computer failure or malfunction, or any    *
*  and all other commercial damages or losses, even if such party      *
*  shall have been informed of the possibility of such damages. This   *
*  limitation of liability shall not apply to liability for death or   *
*  personal injury resulting from such party's negligence to the       *
*  extent applicable law prohibits such limitation. Some               *
*  jurisdictions do not allow the exclusion or limitation of           *
*  incidental or consequential damages, so this exclusion and          *
*  limitation may not apply to You.                                    *
*                                                                      *
************************************************************************

8. Litigation
-------------

Any litigation relating to this License may be brought only in the
courts of a jurisdiction where the defendant maintains its principal
place of business and such litigation shall be governed by laws of that
jurisdiction, without reference to its conflict-of-law provisions.
Nothing in this Section shall prevent a party's ability to bring
cross-claims or counter-claims.

9. Miscellaneous
----------------

This License represents the complete agreement concerning the subject
matter hereof. If any provision of this License is held to be
unenforceable, such provision shall be reformed only to the extent
necessary to make it enforceable. Any law or regulation which provides
that the language of a contract shall be construed against the drafter
shall not be used to construe this License against a Contributor.

10. Versions of the License
---------------------------

10.1. New Versions

Mozilla Foundation is the license steward. Except as provided in Section
10.3, no one other than the license steward has the right to modify or
publish new versions of this License. Each version will be given a
distinguishing version number.

10.2. Effect of New Versions

You may distribute the Covered Software under the terms of the version
of the License under which You originally received the Covered Software,
or under the terms of any subsequent version published by the license
steward.

10.3. Modified Versions

If you create software not governed by this License, and you want to
create a new license for such software, you may create and use a
modified version of this License if you rename the license and remove
any references to the name of the license steward (except to note that
such modified license differs from this License).

10.4. Distributing Source Code Form that is Incompatible With Secondary
Licenses

If You choose to distribute Source Code Form that is Incompatible With
Secondary Licenses under the terms of this version of the License, the
notice described in Exhibit B of this License must be attached.

Exhibit A - Source Code Form License Notice
-------------------------------------------

  This Source Code Form is subject to the terms of the Mozilla Public
  License, v. 2.0. If a copy of the MPL was not distributed with this
  file, You can obtain one at https://mozilla.org/MPL/2.0/.

If it is not possible or desirable to put the notice in a particular
file, then You may include the notice in a location (such as a LICENSE
file in a relevant directory) where a recipient would be likely to look
for such a notice.

You may add additional accurate notices of copyright ownership.

Exhibit B - "Incompatible With Secondary Licenses" Notice
---------------------------------------------------------

  This Source Code Form is "Incompatible With Secondary Licenses", as
  defined by the Mozilla Public License, v. 2.0.
'@
$Standard['BSL-1.0'] = @'
Boost Software License - Version 1.0 - August 17th, 2003

Permission is hereby granted, free of charge, to any person or organization
obtaining a copy of the software and accompanying documentation covered by
this license (the "Software") to use, reproduce, display, distribute,
execute, and transmit the Software, and to prepare derivative works of the
Software, and to permit third-parties to whom the Software is furnished to
do so, all subject to the following:

The copyright notices in the Software and this entire statement, including
the above license grant, this restriction and the following disclaimer,
must be included in all copies of the Software, in whole or in part, and
all derivative works of the Software, unless such copies or derivative
works are solely in the form of machine-executable object code generated by
a source language processor.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE, TITLE AND NON-INFRINGEMENT. IN NO EVENT
SHALL THE COPYRIGHT HOLDERS OR ANYONE DISTRIBUTING THE SOFTWARE BE LIABLE
FOR ANY DAMAGES OR OTHER LIABILITY, WHETHER IN CONTRACT, TORT OR OTHERWISE,
ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
'@
$Standard['CC0-1.0'] = @'
Creative Commons Legal Code

CC0 1.0 Universal

    CREATIVE COMMONS CORPORATION IS NOT A LAW FIRM AND DOES NOT PROVIDE
    LEGAL SERVICES. DISTRIBUTION OF THIS DOCUMENT DOES NOT CREATE AN
    ATTORNEY-CLIENT RELATIONSHIP. CREATIVE COMMONS PROVIDES THIS
    INFORMATION ON AN "AS-IS" BASIS. CREATIVE COMMONS MAKES NO WARRANTIES
    REGARDING THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS
    PROVIDED HEREUNDER, AND DISCLAIMS LIABILITY FOR DAMAGES RESULTING FROM
    THE USE OF THIS DOCUMENT OR THE INFORMATION OR WORKS PROVIDED
    HEREUNDER.

Statement of Purpose

The laws of most jurisdictions throughout the world automatically confer
exclusive Copyright and Related Rights (defined below) upon the creator
and subsequent owner(s) (each and all, an "owner") of an original work of
authorship and/or a database (each, a "Work").

Certain owners wish to permanently relinquish those rights to a Work for
the purpose of contributing to a commons of creative, cultural and
scientific works ("Commons") that the public can reliably and without fear
of later claims of infringement build upon, modify, incorporate in other
works, reuse and redistribute as freely as possible in any form whatsoever
and for any purposes, including without limitation commercial purposes.
These owners may contribute to the Commons to promote the ideal of a free
culture and the further production of creative, cultural and scientific
works, or to gain reputation or greater distribution for their Work in
part through the use and efforts of others.

For these and/or other purposes and motivations, and without any
expectation of additional consideration or compensation, the person
associating CC0 with a Work (the "Affirmer"), to the extent that he or she
is an owner of Copyright and Related Rights in the Work, voluntarily
elects to apply CC0 to the Work and publicly distribute the Work under its
terms, with knowledge of his or her Copyright and Related Rights in the
Work and the meaning and intended legal effect of CC0 on those rights.

1. Copyright and Related Rights. A Work made available under CC0 may be
protected by copyright and related or neighboring rights ("Copyright and
Related Rights"). Copyright and Related Rights include, but are not
limited to, the following:

  i. the right to reproduce, adapt, distribute, perform, display,
     communicate, and translate a Work;
 ii. moral rights retained by the original author(s) and/or performer(s);
iii. publicity and privacy rights pertaining to a person's image or
     likeness depicted in a Work;
 iv. rights protecting against unfair competition in regards to a Work,
     subject to the limitations in paragraph 4(a), below;
  v. rights protecting the extraction, dissemination, use and reuse of data
     in a Work;
 vi. database rights (such as those arising under Directive 96/9/EC of the
     European Parliament and of the Council of 11 March 1996 on the legal
     protection of databases, and under any national implementation
     thereof, including any amended or successor version of such
     directive); and
vii. other similar, equivalent or corresponding rights throughout the
     world based on applicable law or treaty, and any national
     implementations thereof.

2. Waiver. To the greatest extent permitted by, but not in contravention
of, applicable law, Affirmer hereby overtly, fully, permanently,
irrevocably and unconditionally waives, abandons, and surrenders all of
Affirmer's Copyright and Related Rights and associated claims and causes
of action, whether now known or unknown (including existing as well as
future claims and causes of action), in the Work (i) in all territories
worldwide, (ii) for the maximum duration provided by applicable law or
treaty (including future time extensions), (iii) in any current or future
medium and for any number of copies, and (iv) for any purpose whatsoever,
including without limitation commercial, advertising or promotional
purposes (the "Waiver"). Affirmer makes the Waiver for the benefit of each
member of the public at large and to the detriment of Affirmer's heirs and
successors, fully intending that such Waiver shall not be subject to
revocation, rescission, cancellation, termination, or any other legal or
equitable action to disrupt the quiet enjoyment of the Work by the public
as contemplated by Affirmer's express Statement of Purpose.

3. Public License Fallback. Should any part of the Waiver for any reason
be judged legally invalid or ineffective under applicable law, then the
Waiver shall be preserved to the maximum extent permitted taking into
account Affirmer's express Statement of Purpose. In addition, to the
extent the Waiver is so judged Affirmer hereby grants to each affected
person a royalty-free, non transferable, non sublicensable, non exclusive,
irrevocable and unconditional license to exercise Affirmer's Copyright and
Related Rights in the Work (i) in all territories worldwide, (ii) for the
maximum duration provided by applicable law or treaty (including future
time extensions), (iii) in any current or future medium and for any number
of copies, and (iv) for any purpose whatsoever, including without
limitation commercial, advertising or promotional purposes (the
"License"). The License shall be deemed effective as of the date CC0 was
applied by Affirmer to the Work. Should any part of the License for any
reason be judged legally invalid or ineffective under applicable law, such
partial invalidity or ineffectiveness shall not invalidate the remainder
of the License, and in such case Affirmer hereby affirms that he or she
will not (i) exercise any of his or her remaining Copyright and Related
Rights in the Work or (ii) assert any associated claims and causes of
action with respect to the Work, in either case contrary to Affirmer's
express Statement of Purpose.

4. Limitations and Disclaimers.

 a. No trademark or patent rights held by Affirmer are waived, abandoned,
    surrendered, licensed or otherwise affected by this document.
 b. Affirmer offers the Work as-is and makes no representations or
    warranties of any kind concerning the Work, express, implied,
    statutory or otherwise, including without limitation warranties of
    title, merchantability, fitness for a particular purpose, non
    infringement, or the absence of latent or other defects, accuracy, or
    the present or absence of errors, whether or not discoverable, all to
    the greatest extent permissible under applicable law.
 c. Affirmer disclaims responsibility for clearing rights of other persons
    that may apply to the Work or any use thereof, including without
    limitation any person's Copyright and Related Rights in the Work.
    Further, Affirmer disclaims responsibility for obtaining any necessary
    consents, permissions or other rights required for any use of the
    Work.
 d. Affirmer understands and acknowledges that Creative Commons is not a
    party to this document and has no duty or obligation with respect to
    this CC0 or use of the Work.
'@
$Standard['Unlicense'] = @'
This is free and unencumbered software released into the public domain.

Anyone is free to copy, modify, publish, use, compile, sell, or
distribute this software, either in source code form or as a compiled
binary, for any purpose, commercial or non-commercial, and by any
means.

In jurisdictions that recognize copyright laws, the author or authors
of this software dedicate any and all copyright interest in the
software to the public domain. We make this dedication for the benefit
of the public at large and to the detriment of our heirs and
successors. We intend this dedication to be an overt act of
relinquishment in perpetuity of all present and future rights to this
software under copyright law.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
IN NO EVENT SHALL THE AUTHORS BE LIABLE FOR ANY CLAIM, DAMAGES OR
OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE,
ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR
OTHER DEALINGS IN THE SOFTWARE.

For more information, please refer to <http://unlicense.org/>
'@
$Standard['OFL-1.1'] = @'
{COPYRIGHT}

This Font Software is licensed under the SIL Open Font License,
Version 1.1.

This license is copied below, and is also available with a FAQ at:
http://scripts.sil.org/OFL

-----------------------------------------------------------
SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007
-----------------------------------------------------------

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font
creation efforts of academic and linguistic communities, and to
provide a free and open framework in which fonts may be shared and
improved in partnership with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply to
any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software
components as distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to,
deleting, or substituting -- in part or in whole -- any of the
components of the Original Version, by changing formats or by porting
the Font Software to a new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed,
modify, redistribute, and sell modified and unmodified copies of the
Font Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components, in
Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the
corresponding Copyright Holder. This restriction only applies to the
primary font name as presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created using
the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
'@

# Texts of the parts that are not crates (checked against the LICENSE files in their repositories).
$whisperCppLicense = $Standard['MIT'].Replace('{COPYRIGHT}', 'Copyright (c) 2023-2026 The ggml authors')
$whisperModelLicense = $Standard['MIT'].Replace('{COPYRIGHT}', 'Copyright (c) 2022 OpenAI')

# What kind of license a text is, by a phrase only that license has (for headings and order).
$kinds = @(
  @('Apache License 2.0', 'TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION'),
  @('MIT License', 'Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files'),
  @('BSD License', 'Redistribution and use in source and binary forms'),
  @('ISC License', 'Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that'),
  @('BSD Zero Clause License', 'Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted.'),
  @('zlib License', "This software is provided 'as-is', without any express or implied warranty"),
  @('Boost Software License 1.0', 'Boost Software License - Version 1.0'),
  @('Unicode License v3', 'UNICODE LICENSE V3'),
  @('Mozilla Public License 2.0', 'Mozilla Public License Version 2.0'),
  @('Community Data License Agreement - Permissive 2.0', 'Community Data License Agreement - Permissive - Version 2.0'),
  @('SIL Open Font License 1.1', 'SIL OPEN FONT LICENSE Version 1.1'),
  @('CC0 1.0 Universal', 'CC0 1.0 Universal'),
  @('The Unlicense', 'This is free and unencumbered software released into the public domain')
)
$kindNames = @($kinds | ForEach-Object { $_[0] }) + @('Several licenses in one file', 'Other license or notice')

# ---------------------------------------------------------------- helpers
# Same text, same result: Unix line ends, nothing at the ends of lines, no empty lines around it.
function Format-LicenseText([string]$t) {
  $t = $t.Replace([string][char]0xFEFF, '').Replace("`r`n", "`n").Replace("`r", "`n")
  $t = [regex]::Replace($t, '[^\S\n]+(?=\n)', '')
  $t = [regex]::Replace($t, '^\n+', '')
  return $t.TrimEnd()
}

function Read-LicenseFile([string]$path) {
  $bytes = [System.IO.File]::ReadAllBytes($path)
  if ($bytes.Length -ge 2 -and $bytes[0] -eq 0xFF -and $bytes[1] -eq 0xFE) { $t = [System.Text.Encoding]::Unicode.GetString($bytes) }
  elseif ($bytes.Length -ge 2 -and $bytes[0] -eq 0xFE -and $bytes[1] -eq 0xFF) { $t = [System.Text.Encoding]::BigEndianUnicode.GetString($bytes) }
  else {
    try { $t = $utf8Strict.GetString($bytes) } catch { $t = [System.Text.Encoding]::GetEncoding(1252).GetString($bytes) }
  }
  return (Format-LicenseText $t)
}

function Get-TextId([string]$t) {
  return [System.BitConverter]::ToString($sha256.ComputeHash($utf8.GetBytes($t))).Replace('-', '')
}

# Sorting that doesn't depend on the PC's language settings (plain character order).
function Sort-ByKey($items, [scriptblock]$keyOf) {
  $sorted = New-Object 'System.Collections.Generic.SortedDictionary[string,object]' -ArgumentList ([System.StringComparer]::Ordinal)
  $i = 0
  foreach ($item in @($items)) {
    $sorted[([string](& $keyOf $item)) + [char]0 + $i.ToString('D9')] = $item
    $i++
  }
  return , @($sorted.Values)
}

# By name, then by version with its numbers compared as numbers (0.9 before 0.10).
function Get-CrateKey([string]$name, [string]$version) {
  $v = [regex]::Replace($version, '\d+', [System.Text.RegularExpressions.MatchEvaluator] { param($m) $m.Value.PadLeft(9, '0') })
  return ($name.ToLowerInvariant() + ' ' + $v + ' ' + $name)
}

function Get-Authors($package) {
  $names = @($package.authors | ForEach-Object { [regex]::Replace([string]$_, '\s*<[^>]*>', '').Trim() } | Where-Object { $_ })
  return ($names -join ', ')
}

# "A AND (B OR C)" -> "A", "(B OR C)": every one of these parts has to be covered.
function Split-LicenseAnd([string]$expression) {
  $parts = @()
  $depth = 0
  $current = ''
  foreach ($token in [regex]::Matches($expression, '\(|\)|[^\s()]+')) {
    $v = $token.Value
    if ($v -eq '(') { $depth++ } elseif ($v -eq ')') { $depth-- }
    if ($depth -eq 0 -and $v -ceq 'AND') { $parts += $current; $current = '' } else { $current += " $v" }
  }
  $parts += $current
  return , $parts
}

# The standard texts to give for a crate that has no license file: the ones its license
# expression names. Nothing when a required part has no standard text here.
function Get-StandardIds($package) {
  $found = New-Object System.Collections.Generic.List[string]
  if (-not $package.license) { return $found }
  $elsewhere = @()
  if ($package.name -eq $fontCrate) { $elsewhere = $fontLicenseIds }
  $complete = $true
  foreach ($part in (Split-LicenseAnd $package.license)) {
    $ids = @([regex]::Matches($part, '[A-Za-z0-9][A-Za-z0-9.+-]*') | ForEach-Object { $_.Value } | Where-Object { @('OR', 'AND', 'WITH') -cnotcontains $_ })
    $known = @($ids | Where-Object { $Standard.ContainsKey($_) -and $elsewhere -notcontains $_ })
    $covered = @($ids | Where-Object { $elsewhere -contains $_ })
    if ($known.Count -eq 0 -and $covered.Count -eq 0) { $complete = $false }
    foreach ($id in $known) { if (-not $found.Contains($id)) { $found.Add($id) } }
  }
  if (-not $complete) { $found.Clear() }
  return $found
}

function Get-KindIndex([string]$text) {
  # Without comment marks at the starts of lines (some crates keep the text as a code comment).
  $flat = [regex]::Replace($text, '(?m)^[ \t]*(//+|#+|\*+|>+)[ \t]?', '')
  $flat = [regex]::Replace($flat, '\s+', ' ')
  $hits = @()
  for ($i = 0; $i -lt $kinds.Count; $i++) {
    if ($flat.IndexOf($kinds[$i][1], [System.StringComparison]::OrdinalIgnoreCase) -ge 0) { $hits += $i }
  }
  if ($hits.Count -eq 1) { return $hits[0] }
  if ($hits.Count -gt 1) { return $kinds.Count }
  return ($kinds.Count + 1)
}

# The font's own name and copyright line, from the "name" table inside a .ttf / .otf file.
function Get-FontNames([string]$path) {
  $result = @{ Name = ''; Copyright = '' }
  try {
    $b = [System.IO.File]::ReadAllBytes($path)
    $u16 = { param($at) ([int]$b[$at] -shl 8) -bor [int]$b[$at + 1] }
    $u32 = { param($at) ([int]$b[$at] -shl 24) -bor ([int]$b[$at + 1] -shl 16) -bor ([int]$b[$at + 2] -shl 8) -bor [int]$b[$at + 3] }
    $table = -1
    $tables = & $u16 4
    for ($i = 0; $i -lt $tables; $i++) {
      $record = 12 + 16 * $i
      if ([System.Text.Encoding]::ASCII.GetString($b, $record, 4) -eq 'name') { $table = & $u32 ($record + 8) }
    }
    if ($table -lt 0) { return $result }
    $count = & $u16 ($table + 2)
    $strings = $table + (& $u16 ($table + 4))
    for ($i = 0; $i -lt $count; $i++) {
      $record = $table + 6 + 12 * $i
      if ((& $u16 $record) -ne 3) { continue }   # 3 = the Windows names, stored as UTF-16
      $id = & $u16 ($record + 6)
      $s = [System.Text.Encoding]::BigEndianUnicode.GetString($b, $strings + (& $u16 ($record + 10)), (& $u16 ($record + 8)))
      $s = [regex]::Replace($s, '\s+', ' ').Trim()
      if ($id -eq 0 -and -not $result.Copyright) { $result.Copyright = $s }
      if ($id -eq 4 -and -not $result.Name) { $result.Name = $s }
    }
  } catch { }
  return $result
}

$out = New-Object System.Collections.Generic.List[string]
function Add-Text([string]$text) {
  foreach ($line in $text.Replace("`r", '').Split([char]10)) { $out.Add($line) }
}
# A license text, shown exactly as it is (the fence is longer than any run of ` inside it).
function Add-Fenced([string]$text) {
  $longest = 2
  foreach ($m in [regex]::Matches($text, '`+')) { if ($m.Length -gt $longest) { $longest = $m.Length } }
  $fence = '`' * ($longest + 1)
  $out.Add($fence + 'text')
  Add-Text $text
  $out.Add($fence)
  $out.Add('')
}
function Format-Cell([string]$s) { return $s.Replace('|', '\|') }

# ---------------------------------------------------------------- the list of crates
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) ('quietflow-notices-' + [System.Guid]::NewGuid().ToString('N'))
try {
  $cargoRun = @{
    FilePath = 'cargo'; ArgumentList = @('metadata', '--format-version', '1'); WorkingDirectory = $root
    NoNewWindow = $true; Wait = $true; PassThru = $true
    RedirectStandardOutput = "$tmp.json"; RedirectStandardError = "$tmp.err"
  }
  $cargo = Start-Process @cargoRun
  if ($cargo.ExitCode -ne 0) { throw ("cargo metadata did not work:`n" + [System.IO.File]::ReadAllText("$tmp.err")) }
  $meta = [System.IO.File]::ReadAllText("$tmp.json", $utf8) | ConvertFrom-Json
} finally {
  Remove-Item -LiteralPath "$tmp.json", "$tmp.err" -Force -ErrorAction SilentlyContinue
}
$members = @($meta.workspace_members)
$packages = Sort-ByKey @($meta.packages | Where-Object { $members -notcontains $_.id }) { param($p) Get-CrateKey $p.name $p.version }

# ---------------------------------------------------------------- gather the license texts
$texts = @{}       # text id -> the text and the crates that use it
$crates = New-Object System.Collections.Generic.List[object]
$fontPackages = @()
$withoutFile = New-Object System.Collections.Generic.List[string]
$onlyNamed = New-Object System.Collections.Generic.List[string]
$noText = New-Object System.Collections.Generic.List[string]
$localFolders = New-Object System.Collections.Generic.List[string]

# Notes that a crate uses a text, and says what kind of license the text is.
function Add-Use([string]$text, $crate, [string]$note) {
  $id = Get-TextId $text
  if (-not $texts.ContainsKey($id)) {
    $texts[$id] = @{ Id = $id; Text = $text; Kind = (Get-KindIndex $text); Uses = (New-Object System.Collections.Generic.List[object]) }
  }
  $texts[$id].Uses.Add(@{ Crate = $crate; Note = $note })
  return $texts[$id].Kind
}

foreach ($p in $packages) {
  $crate = @{
    Name = $p.name; Version = $p.version; Label = "$($p.name) $($p.version)"; Key = (Get-CrateKey $p.name $p.version)
    License = [string]$p.license; Repository = [string]$p.repository; Numbers = (New-Object System.Collections.Generic.List[int])
  }
  if (-not $crate.License) { $crate.License = 'see its license file' }
  if (-not $crate.Repository) { $crate.Repository = "https://crates.io/crates/$($p.name)" }
  $crates.Add($crate)
  if ($p.name -eq $fontCrate) { $fontPackages += $p }

  $dir = Split-Path -Parent $p.manifest_path
  $localFolders.Add((Split-Path -Parent $dir))
  $files = @(Get-ChildItem -LiteralPath $dir -File -Force | Where-Object { ($_.Name -match $licenseName -or $_.Name -match $noticeName) -and $_.Name -notmatch $notText })
  # A license file the package names itself (license-file in Cargo.toml), whatever it is called.
  $declared = ''
  if ($p.license_file -and (Test-Path -LiteralPath (Join-Path $dir $p.license_file) -PathType Leaf)) {
    $declaredFile = Get-Item -LiteralPath (Join-Path $dir $p.license_file)
    $declared = $declaredFile.FullName
    if (-not ($files | Where-Object { $_.FullName -eq $declared })) { $files += $declaredFile }
  }
  $hasFile = $false   # a license file
  $hasText = $false   # ...that holds the text of a license, not just a line that names one
  foreach ($f in (Sort-ByKey $files { param($f) $f.Name.ToLowerInvariant() + ' ' + $f.Name })) {
    $text = Read-LicenseFile $f.FullName
    if (-not $text) { continue }
    $kind = Add-Use $text $crate ('`' + $f.Name + '`')
    if ($f.FullName -eq $declared) { $hasFile = $true; $hasText = $true }
    elseif ($f.Name -match $licenseName) {
      $hasFile = $true
      if ($kind -le $kinds.Count) { $hasText = $true }
    }
  }
  if (-not $hasText) {
    # Give the standard text of the license the package names.
    $ids = @(Get-StandardIds $p)
    if ($ids.Count -eq 0) {
      if (-not $hasFile) { $noText.Add("$($crate.Label) [$($p.license)]") }
      continue
    }
    if ($hasFile) {
      $note = 'standard text: its own file only names the license'
      $onlyNamed.Add("$($crate.Label) [$($p.license)] -> $($ids -join ' + ')")
    } else {
      $note = 'no license file in its package'
      $withoutFile.Add("$($crate.Label) [$($p.license)] -> $($ids -join ' + ')")
    }
    $authors = Get-Authors $p
    if ($authors) { $note += "; authors: $authors" }
    foreach ($id in $ids) {
      $null = Add-Use (Format-LicenseText $Standard[$id].Replace('{COPYRIGHT}', $genericCopyright)) $crate $note
    }
  }
}
if ($noText.Count -gt 0) {
  throw ("These crates have no license file, and tools\make-notices.ps1 has no standard text for their license. Add the text to `$Standard there, then run this again:`n  " + ($noText -join "`n  "))
}

# Number the texts: by kind of license, then by the first crate that uses each.
$number = 0
$ordered = Sort-ByKey $texts.Values { param($t) ('{0:D2} {1} {2}' -f $t.Kind, $t.Uses[0].Crate.Key, $t.Id) }
foreach ($t in $ordered) {
  $number++
  $t.Number = $number
  foreach ($u in $t.Uses) { if (-not $u.Crate.Numbers.Contains($number)) { $u.Crate.Numbers.Add($number) } }
}

# ---------------------------------------------------------------- write the file
Add-Text @'
# Third-party notices for QuietFlow

QuietFlow is made with the help of open-source software, speech models and fonts made by other
people. Their licenses ask that their copyright notices and license terms come along with every
copy of the program, and this file is that copy. You don't need to do anything with it to use
QuietFlow.

QuietFlow itself has its own license, in `LICENSE.md`. The licenses in this file cover only the
third-party parts named here, not QuietFlow as a whole.

1. [Programs, speech models and fonts that come with QuietFlow](#1-programs-speech-models-and-fonts-that-come-with-quietflow)
2. [Rust crates QuietFlow is built from](#2-rust-crates-quietflow-is-built-from)
3. [License texts of the crates](#3-license-texts-of-the-crates)

This file is written by `tools/make-notices.ps1` from the project's list of dependencies. Please
don't edit it by hand: run that script again instead.

## 1. Programs, speech models and fonts that come with QuietFlow

### whisper.cpp (the Whisper speech program)

The speech program in QuietFlow's `whisper` folder (`whisper-cli`, `whisper-server` and the
`whisper` and `ggml` libraries next to them) is whisper.cpp, as built and released by its authors
at <https://github.com/ggml-org/whisper.cpp>. It is under the MIT License:

'@
Add-Fenced $whisperCppLicense
Add-Text @'
### Whisper speech models

The speech model files QuietFlow uses (such as `ggml-base.en.bin`, which comes with the
installers) are OpenAI's Whisper models from <https://github.com/openai/whisper>, converted to
whisper.cpp's file format (<https://huggingface.co/ggerganov/whisper.cpp>). They are under the MIT
License:

'@
Add-Fenced $whisperModelLicense

if (@($fontPackages).Count -gt 0) {
  foreach ($p in $fontPackages) {
    $fontDir = Join-Path (Split-Path -Parent $p.manifest_path) 'fonts'
    $fonts = Sort-ByKey @(Get-ChildItem -LiteralPath $fontDir -File | Where-Object { $_.Name -match '\.(ttf|otf|ttc)$' }) { param($f) $f.Name.ToLowerInvariant() + ' ' + $f.Name }
    $fontTexts = Sort-ByKey @(Get-ChildItem -LiteralPath $fontDir -File | Where-Object { $_.Name -match '\.(txt|md)$' }) { param($f) $f.Name.ToLowerInvariant() + ' ' + $f.Name }
    Add-Text @"
### Fonts

QuietFlow's window is drawn with egui, which builds these fonts into the program. They come from
the crate ``$($p.name)`` $($p.version) (<https://github.com/emilk/egui>):

| Font file | Font | Copyright line inside the font file | License | Text below |
|---|---|---|---|---|
"@
    foreach ($f in $fonts) {
      $names = Get-FontNames $f.FullName
      $info = $fontInfo[$f.Name]
      if (-not $info) { $info = @('', 'see the texts below') }
      $where = ''
      if ($info[0]) { $where = '`' + $info[0] + '`' }
      $copyright = $names.Copyright
      if (-not $copyright) { $copyright = '(none; see the license text)' }
      $out.Add(('| `{0}` | {1} | {2} | {3} | {4} |' -f $f.Name, (Format-Cell $names.Name), (Format-Cell $copyright), $info[1], $where))
    }
    $out.Add('')
    foreach ($f in $fontTexts) {
      $text = Read-LicenseFile $f.FullName
      if (-not $text) { continue }
      $for = @($fonts | Where-Object { $fontInfo[$_.Name] -and $fontInfo[$_.Name][0] -eq $f.Name } | ForEach-Object { '`' + $_.Name + '`' })
      $title = '#### `' + $f.Name + '`'
      if ($for.Count -gt 0) { $title += ' (for ' + ($for -join ', ') + ')' }
      $out.Add($title)
      $out.Add('')
      Add-Fenced $text
    }
  }
} else {
  Write-Warning "The crate $fontCrate is not among the dependencies, so the notices have no part about fonts."
}

$afterFonts = @'
### Microsoft Visual C++ runtime files (Windows installers only)

Next to the Whisper program, the Windows installers put Microsoft's Visual C++ runtime files (such
as `vcruntime140.dll` and `msvcp140.dll`, Copyright (c) Microsoft Corporation) and the OpenMP
runtime `libomp140*.dll` that comes with Visual Studio (LLVM's OpenMP library, under the Apache
License 2.0 with LLVM exceptions: <https://llvm.org/LICENSE.txt>). They are included unchanged and
passed on under Microsoft's terms for the redistributable files of Visual Studio:
<https://visualstudio.microsoft.com/license-terms/> and
<https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution>.

### SDL (Windows x64 installer only)

whisper.cpp's Windows x64 release includes `SDL2.dll`, the Simple DirectMedia Layer library,
Copyright (C) 1997-2023 Sam Lantinga, under the zlib license: <https://www.libsdl.org/license.php>.

## 2. Rust crates QuietFlow is built from

QuietFlow is written in Rust and built from the crates (code libraries) below, {CRATES} in all. Not
every crate is in every installer: some are only used on Windows, on macOS or on Linux, and some
only while building. The source code of each crate is at the address in its row and on
<https://crates.io>. The last column gives the numbers of the texts in part 3 that belong to the
crate.

| Crate | Version | License | Source | Texts |
|---|---|---|---|---|
'@
Add-Text $afterFonts.Replace('{CRATES}', [string]$crates.Count)
foreach ($c in $crates) {
  $out.Add(('| {0} | {1} | {2} | {3} | {4} |' -f (Format-Cell $c.Name), (Format-Cell $c.Version), (Format-Cell $c.License), (Format-Cell $c.Repository), ($c.Numbers -join ', ')))
}
Add-Text @'

## 3. License texts of the crates

Each text appears once, with the crates it belongs to listed above it and, in brackets, the name of
the file it was taken from in that crate's package. Some packages name their license without
carrying its text: for those the standard text of that license is given, and the crate is marked
"no license file in its package" or "standard text", with its authors as the package names them.

'@
foreach ($t in $ordered) {
  $out.Add("### Text $($t.Number): $($kindNames[$t.Kind])")
  $out.Add('')
  foreach ($u in $t.Uses) { $out.Add("- $($u.Crate.Label) ($($u.Note))") }
  $out.Add('')
  Add-Fenced $t.Text
}
while ($out.Count -gt 0 -and $out[$out.Count - 1] -eq '') { $out.RemoveAt($out.Count - 1) }
$result = ($out -join "`n") + "`n"

# Never let a folder name from this PC into a file that is published.
$private = @($env:USERPROFILE, $env:CARGO_HOME, $root) + @($localFolders | Select-Object -Unique) | Where-Object { $_ }
foreach ($folder in $private) {
  foreach ($form in @($folder, $folder.Replace('\', '/'))) {
    if ($result.IndexOf($form, [System.StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "The notices would contain a folder name from this PC ($form). Nothing was written." }
  }
}

[System.IO.File]::WriteAllText($outFile, $result, $utf8)
"THIRD_PARTY_NOTICES.md: {0} crates, {1} different license texts, {2:N0} bytes" -f $crates.Count, @($ordered).Count, $utf8.GetByteCount($result)
"{0} crates have no license file in their package and got the standard text of their license:" -f $withoutFile.Count
$withoutFile | ForEach-Object { "  $_" }
"{0} crates have a license file that only names the license, and got the standard text as well:" -f $onlyNamed.Count
$onlyNamed | ForEach-Object { "  $_" }
