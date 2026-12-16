// SPDX-License-Identifier: GPL-3.0-or-later
import java.nio.file.Files;
import java.io.PrintWriter;
import java.util.*;

public class ScopeReference extends ExtendedReference {
    // Store only actual decision/target differences. Diagnostics such as
    // CantPlayAi versus AnotherTime are not part of the player's action.
    public static void main(String[] args) throws Exception {
        var tmp=Files.createTempFile("ai-profiles",".txt");
        tmp.toFile().deleteOnExit();
        String[] original=actions;
        try(var out=new PrintWriter(args[1])){
            for(String group:List.of("spells","extended","additional")){
                List<String> baseline=List.of();
                for(String mode:List.of("Default","Cautious","Experimental","Reckless")){
                    var options=new String[]{args[0],tmp.toString(),mode};
                    actions=original;
                    completeCards=false;
                    if(group.equals("spells"))SpellReference.main(options);
                    else if(group.equals("extended"))ExtendedReference.main(options);
                    else AdditionalReference.main(options);
                    var result=Files.readAllLines(tmp);
                    if(mode.equals("Default"))baseline=result;
                    if(result.size()!=baseline.size() || result.size()!=actions.length*50)throw new AssertionError(mode);
                    out.printf("%s %s %d%n",group,mode,result.size());
                    for(int i=0;i<result.size();i++){
                        var line=result.get(i).split(" ");
                        var orig=baseline.get(i).split(" ");
                        for(int j=0;j<10;j++)if(!orig[j].equals(line[j]))throw new AssertionError(i);
                        if(orig[10].equals("cast")!=line[10].equals("cast")||!line[11].equals(orig[11])){
                            out.printf("%d %s %s%n",i,line[10],line[11]);
                        }
                    }
                }
            }
        }
    }
}

