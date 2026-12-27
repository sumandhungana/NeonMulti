import java.util.*; import java.io.*;
class Ask { public static void main(String[] a) throws IOException {
  System.out.print("Name? "); Scanner in = new Scanner(System.in); String name = in.nextLine(); System.out.print("Numbers? "); int n = in.nextInt(), sum = 0; for (int i = 0; i < n; i++) sum += in.nextInt();
  System.out.println(name + " " + sum); in.nextLine(); while (in.hasNextLine()) { String l = in.nextLine(); if (l.equals("-")) break; System.out.println("[" + l + "]"); }
  while (in.hasNext()) System.out.print(in.next() + "|"); System.out.println(in.hasNextLine()); in.nextInt(); } }
